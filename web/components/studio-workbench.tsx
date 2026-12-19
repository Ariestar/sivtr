"use client";

import { useState } from "react";
import {
  BookOpen,
  Eye,
  Info,
  Layers,
  Loader2,
  Paperclip,
  RefreshCw,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { revisionLabel } from "@/lib/studio";
import { DEFAULT_STUDIO_FIELD_ACTIONS } from "@/lib/studio-field-actions";
import {
  normalizeSelection,
  type StudioFieldAction,
} from "@/lib/studio-editor";
import { StudioAttachmentsPanel } from "@/components/studio/studio-attachments-panel";
import { StudioBranchBoard } from "@/components/studio/studio-branch-board";
import { StudioComposePanel } from "@/components/studio/studio-compose-panel";
import { StudioContextPanel } from "@/components/studio/studio-context-panel";
import { StudioDraftHeader } from "@/components/studio/studio-draft-header";
import { StudioFieldActionDialog } from "@/components/studio/studio-field-action-dialog";
import { StudioInspector } from "@/components/studio/studio-inspector";
import { StudioLanding } from "@/components/studio/studio-landing";
import { StudioMarksPanel } from "@/components/studio/studio-marks-panel";
import { StudioPreview } from "@/components/studio/studio-preview";
import { StudioReader } from "@/components/studio/studio-reader";
import { StudioSessionStage } from "@/components/studio/studio-session-stage";
import { StudioCloudPanel } from "@/components/studio/studio-cloud-panel";
import { StudioSharePanel } from "@/components/studio/studio-share-panel";
import { StudioVersionsPanel } from "@/components/studio/studio-versions-panel";
import { useStudioWorkbench } from "@/components/studio/use-studio-workbench";

const PANEL_TABS = [
  { value: "inspect", label: "Inspect", title: "Inspector" },
  { value: "marks", label: "Marks", title: "Marks" },
  { value: "versions", label: "Versions", title: "Versions" },
  { value: "compose", label: "Compose", title: "Compose sessions" },
  { value: "context", label: "Context", title: "Context preview" },
];

const OUTPUT_TABS = [
  { value: "preview", label: "Preview", icon: Eye },
  { value: "reader", label: "Reader", icon: BookOpen },
  { value: "attachments", label: "Attachments", icon: Paperclip },
];

const TAB_CONTENT_CLASS = "p-4 focus-visible:outline-none data-[state=inactive]:hidden";

export function StudioWorkbench({
  source,
  fieldActions,
}: {
  source: string;
  fieldActions?: StudioFieldAction[];
}) {
  const studio = useStudioWorkbench(source);
  const { phase, actionError, busy } = studio;
  const actions = fieldActions ?? DEFAULT_STUDIO_FIELD_ACTIONS;
  const [showBranches, setShowBranches] = useState(false);

  if (phase === "idle") {
    return <StudioLanding />;
  }

  const draft = studio.draft;

  if (phase === "loading" || phase === "error" || !draft) {
    const loading = phase === "loading";
    return (
      <Panel>
        <PanelHeader
          icon={loading ? Layers : Info}
          title={loading ? "Capturing session" : "Studio could not open this session"}
        />
        <div className="space-y-3 p-4">
          {loading ? (
            <p className="flex items-center gap-1.5 text-xs text-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" /> Loading the local capture…
            </p>
          ) : null}
          <p className="break-all font-mono text-[11px] text-muted">{source || "No source session"}</p>
          {actionError ? <p role="alert" className="text-xs leading-5 text-danger">{actionError}</p> : null}
          {phase === "error" ? (
            <Button variant="outline" size="sm" onClick={studio.reload}>
              <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" /> Retry capture
            </Button>
          ) : null}
        </div>
      </Panel>
    );
  }

  const confirm = studio.confirm;
  return (
    <div className="space-y-4">
      <StudioDraftHeader
        source={source}
        seedRevision={studio.seedRevision}
        active={studio.active}
        destinationRevisions={{
          branch: studio.drafts.branch?.revision,
          cloud: studio.drafts.cloud?.revision,
          share: studio.drafts.share?.revision,
        }}
        draftName={draft.name}
        draftRevision={draft.revision}
        viewHead={studio.viewHead}
        canStep={studio.canStep}
        canFork={draft.items.length > 0}
        busy={busy}
        actionError={actionError}
        notice={studio.notice}
        branchResult={studio.branchResult}
        branchesOpen={showBranches}
        onToggleBranches={() => setShowBranches((open) => !open)}
        onRefreshViews={studio.refreshViews}
        onSelectDestination={studio.selectDestination}
        onRenameDraft={studio.renameDraft}
        onRequestSaveVersion={studio.requestSaveVersion}
        onHistoryStep={studio.historyStep}
        onRequestFork={studio.requestFork}
        onDismissError={studio.dismissError}
        onDismissNotice={studio.dismissNotice}
        onDismissBranchResult={studio.dismissBranchResult}
      />

      <p className="sr-only" role="status" aria-live="polite">{studio.announce}</p>

      {showBranches ? (
        <StudioBranchBoard
          source={source}
          active={studio.active}
          draftName={draft.name}
          draftRevision={draft.revision}
          draftItems={draft.items}
          busy={busy}
          onOpenRevisionResult={studio.openRevisionItems}
          onRequestForkRevision={studio.requestForkRevision}
          onRefreshViews={studio.refreshViews}
        />
      ) : null}

      <div className="grid grid-cols-1 items-start gap-4 xl:grid-cols-[minmax(0,1fr)_400px]">
        <div className="min-w-0 space-y-4">
          <StudioSessionStage
            draft={{
              destination: studio.active,
              source: source || "active draft",
              revision: draft.revision,
              items: draft.items,
              selected: normalizeSelection(draft.selected, draft.items.length),
              focus: draft.focus,
            }}
            marks={studio.marks}
            panes={studio.panes}
            clipboard={studio.clipboard}
            pasteAt={studio.currentPasteAt}
            busy={busy}
            linkPairs={studio.linkPairs}
            onLinkPairsChange={studio.setLinkPairs}
            onDraftStateChange={studio.handleDraftStateChange}
            onDraftReorder={studio.reorderDraft}
            onDraftKeep={() => studio.applySelection("keep")}
            onDraftExclude={() => studio.applySelection("exclude")}
            onDraftCopy={studio.copyDraftSelection}
            onDraftCut={studio.cutDraftSelection}
            onPaneStateChange={studio.updatePaneState}
            onRemovePane={studio.removePane}
            onAddPane={studio.addPane}
            onCopyPane={studio.copyPane}
            onAddPaneToCompose={studio.addPaneRevisionToCompose}
            onPasteAtChange={studio.changePasteAt}
            onPaste={studio.pasteClipboard}
            onClearClipboard={studio.clearClipboard}
            librarySessions={studio.librarySessions}
            libraryError={studio.libraryError}
            libraryBusy={studio.libraryBusy}
            onLoadLibrary={studio.loadLibrary}
            onAnnounce={studio.setAnnounce}
          />

          <Panel>
            <Tabs defaultValue="preview">
              <TabsList className="grid grid-cols-3" aria-label="Output tools">
                {OUTPUT_TABS.map(({ value, label, icon: Icon }) => (
                  <TabsTrigger key={value} value={value} className="flex h-11 items-center justify-center gap-1.5 border-r-0 px-3 py-0">
                    <Icon className="h-3.5 w-3.5" aria-hidden="true" />
                    {label}
                  </TabsTrigger>
                ))}
              </TabsList>
              <TabsContent
                value="preview"
                forceMount
                className={`${TAB_CONTENT_CLASS} max-h-[640px] overflow-y-auto`}
              >
                <StudioPreview destination={studio.active} revision={draft.revision} items={draft.items} />
              </TabsContent>
              <TabsContent
                value="reader"
                forceMount
                className={`${TAB_CONTENT_CLASS} max-h-[640px] overflow-y-auto`}
              >
                <StudioReader
                  items={draft.items}
                  marks={studio.marks}
                  busy={busy}
                  onFocusPosition={studio.focusPosition}
                  onToggleFold={(position) => studio.toggleMarkAt(position, "fold")}
                />
              </TabsContent>
              <TabsContent
                value="attachments"
                forceMount
                className={`${TAB_CONTENT_CLASS} max-h-[720px] overflow-y-auto`}
              >
                <StudioAttachmentsPanel
                  revision={draft.revision}
                  items={draft.items}
                  source={source}
                  busy={busy}
                  onAttach={studio.attachAttachment}
                  onDetach={studio.detachAttachment}
                />
              </TabsContent>
            </Tabs>
          </Panel>

          {studio.active === "cloud" ? (
            <StudioCloudPanel source={source} draftRevision={draft.revision} />
          ) : null}

          {studio.active === "share" ? (
            <StudioSharePanel
              draftRevision={draft.revision}
              disclosure={studio.disclosure}
              stale={studio.disclosureStale}
              includeAttachments={studio.includeDisclosureAttachments}
              onIncludeAttachmentsChange={studio.setIncludeDisclosureAttachments}
              onPreview={studio.previewDisclosure}
              busy={busy}
            />
          ) : null}
        </div>

        <aside className="min-w-0" aria-label="Studio panels">
          <Panel>
            <Tabs defaultValue="inspect">
              <TabsList className="grid grid-cols-5" aria-label="Studio tools">
                {PANEL_TABS.map((tab) => (
                  <TabsTrigger
                    key={tab.value}
                    value={tab.value}
                    title={tab.title}
                    className="flex items-center justify-center border-r-0 px-1 py-2.5 text-xs"
                  >
                    {tab.label}
                  </TabsTrigger>
                ))}
              </TabsList>
              <TabsContent value="inspect" forceMount className={TAB_CONTENT_CLASS}>
                <StudioInspector
                  item={studio.focusedItem}
                  position={draft.focus >= 0 ? draft.focus + 1 : 0}
                  itemCount={draft.items.length}
                  revision={draft.revision}
                  busy={busy}
                  fieldActions={actions}
                  onReplaceField={studio.replaceFieldText}
                  onMaskFields={studio.maskFields}
                  onRunFieldAction={studio.runFieldAction}
                />
              </TabsContent>
              <TabsContent value="marks" forceMount className={TAB_CONTENT_CLASS}>
                <StudioMarksPanel
                  marks={studio.marks}
                  marksError={studio.marksError}
                  hasFocusedItem={studio.focusedItem !== null}
                  focusPosition={draft.focus + 1}
                  focusedMarks={studio.focusedMarks}
                  pinnedMarks={studio.pinnedMarks}
                  commentDraft={studio.commentDraft}
                  revision={draft.revision}
                  busy={busy}
                  onCommentDraftChange={studio.setCommentDraft}
                  onToggleMark={studio.toggleMark}
                  onAddComment={studio.addComment}
                  onRemoveComment={studio.removeComment}
                  onFocusMark={(position) => studio.focusPosition(position)}
                  onKeepPinned={studio.keepPinned}
                />
              </TabsContent>
              <TabsContent value="versions" forceMount className={TAB_CONTENT_CLASS}>
                <StudioVersionsPanel
                  views={studio.views}
                  viewsError={studio.viewsError}
                  history={studio.history}
                  historyName={studio.historyName}
                  historyError={studio.historyError}
                  checkpoints={studio.checkpoints}
                  checkpointsError={studio.checkpointsError}
                  checkpointName={studio.checkpointName}
                  onCheckpointNameChange={studio.setCheckpointName}
                  onSaveCheckpoint={studio.saveCheckpoint}
                  onRefreshHistory={studio.refreshActiveHistory}
                  onRefreshCheckpoints={studio.refreshCheckpoints}
                  onLoadView={studio.loadView}
                  onLoadRevision={studio.loadRevision}
                  onLoadCheckpoint={studio.loadCheckpoint}
                  diffResult={studio.diffResult}
                  diffStale={studio.diffStale}
                  canDiff={studio.canDiff}
                  diffDisabledTitle={studio.viewHead ? "Compare the saved head with the current draft" : "Save a named version before comparing"}
                  onPreviewDiff={studio.previewDiff}
                  busy={busy}
                />
              </TabsContent>
              <TabsContent value="compose" forceMount className={TAB_CONTENT_CLASS}>
                <StudioComposePanel
                  active={studio.active}
                  composeParts={studio.composeParts}
                  composeInput={studio.composeInput}
                  onComposeInputChange={studio.setComposeInput}
                  onAddComposeSource={studio.addComposeSource}
                  onAddActiveRevision={studio.addActiveRevision}
                  activeDraftAvailable={Boolean(draft)}
                  options={studio.panes.map((pane) => ({
                    source: pane.source,
                    revision: pane.revision,
                    itemCount: pane.items.length,
                  }))}
                  onAddOption={studio.addPaneToCompose}
                  onMovePart={studio.moveComposePart}
                  onRemovePart={studio.removeComposePart}
                  onCompose={studio.composeDraft}
                  busy={busy}
                />
              </TabsContent>
              <TabsContent value="context" forceMount className={TAB_CONTENT_CLASS}>
                <StudioContextPanel
                  contextBudget={studio.contextBudget}
                  onContextBudgetChange={studio.setContextBudget}
                  contextPreview={studio.contextPreview}
                  stale={studio.contextStale}
                  busy={busy}
                  onPreviewContext={studio.previewContext}
                />
              </TabsContent>
            </Tabs>
          </Panel>
        </aside>
      </div>

      <Dialog open={confirm !== null} onOpenChange={(open) => { if (!open) studio.cancelConfirm(); }}>
        <DialogContent>
          {confirm?.kind === "fork" ? (
            <>
              <DialogHeader>
                <DialogTitle>Create local branch?</DialogTitle>
                <DialogDescription>
                  A new session is written to this device from revision {revisionLabel(confirm.revision)} (
                  {confirm.itemCount} item(s)). The parent revision, saved views, and checkpoints stay unchanged. No
                  provider command runs, and nothing is uploaded or shared.
                </DialogDescription>
              </DialogHeader>
              <div className="flex justify-end gap-2">
                <Button variant="outline" onClick={studio.cancelConfirm}>Cancel</Button>
                <Button variant="primary" onClick={studio.confirmFork} disabled={busy}>Create branch</Button>
              </div>
            </>
          ) : confirm?.kind === "save" ? (
            <>
              <DialogHeader>
                <DialogTitle>Replace saved view &quot;{confirm.name}&quot;?</DialogTitle>
                <DialogDescription>
                  The saved head is {revisionLabel(confirm.head)} and this draft is {revisionLabel(confirm.revision)}.
                  Saving moves the named view head to the draft. The previous revision stays addressable in history;
                  other views are unchanged.
                </DialogDescription>
              </DialogHeader>
              <div className="flex justify-end gap-2">
                <Button variant="outline" onClick={studio.cancelConfirm}>Cancel</Button>
                <Button variant="primary" onClick={studio.confirmSaveHead} disabled={busy}>Replace head</Button>
              </div>
            </>
          ) : null}
        </DialogContent>
      </Dialog>

      <StudioFieldActionDialog
        pending={studio.pendingFieldAction}
        busy={busy}
        onCancel={studio.cancelFieldAction}
        onConfirm={studio.confirmFieldAction}
      />
    </div>
  );
}
