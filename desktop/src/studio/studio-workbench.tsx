import { signal, Text, View } from "nsh";
import { Scroll } from "nsh";
import { Tabs as BaseTabs, Tab } from "nsh/base";
import { revisionLabel } from "../lib/studio";
import { DEFAULT_STUDIO_FIELD_ACTIONS } from "../lib/studio-field-actions";
import {
  normalizeSelection,
  type StudioFieldAction,
} from "../lib/studio-editor";
import { Button } from "../ui/button";
import { Modal } from "../ui/dialog";
import { Icon, type IconName } from "../ui/icon";
import { Panel, PanelHeader } from "../ui/panel";
import { PageScroll } from "../ui/scroll";
import { StudioAttachmentsPanel } from "./studio-attachments-panel";
import { StudioBranchBoard } from "./studio-branch-board";
import { StudioCloudPanel } from "./cloud-panel";
import { StudioComposePanel } from "./studio-compose-panel";
import { StudioContextPanel } from "./studio-context-panel";
import { StudioDraftHeader } from "./studio-draft-header";
import { StudioFieldActionDialog } from "./studio-field-action-dialog";
import { StudioInspector } from "./studio-inspector";
import { StudioLanding } from "./studio-landing";
import { StudioMarksPanel } from "./studio-marks-panel";
import { StudioPreview } from "./studio-preview";
import { StudioReader } from "./studio-reader";
import { StudioSessionStage } from "./studio-session-stage";
import { StudioSharePanel } from "./studio-share-panel";
import { StudioVersionsPanel } from "./studio-versions-panel";
import { useStudioWorkbench } from "./use-studio-workbench";

const PANEL_TABS = [
  { value: "inspect", label: "Inspect", title: "Inspector" },
  { value: "marks", label: "Marks", title: "Marks" },
  { value: "versions", label: "Versions", title: "Versions" },
  { value: "compose", label: "Compose", title: "Compose sessions" },
  { value: "context", label: "Context", title: "Context preview" },
];

const OUTPUT_TABS: { value: string; label: string; icon: IconName }[] = [
  { value: "preview", label: "Preview", icon: "Eye" },
  { value: "reader", label: "Reader", icon: "BookOpen" },
  { value: "attachments", label: "Attachments", icon: "Paperclip" },
];

function CapturePanel(props: {
  source: string;
  loading: boolean;
  error: string | null;
  onRetry: () => void;
}) {
  return (
    <Panel testID="studio-capture-panel">
      <PanelHeader
        icon={props.loading ? "Layers" : "Info"}
        title={props.loading ? "Capturing session" : "Studio could not open this session"}
      />
      <View class="gap-3 p-4">
        <If when={props.loading}>
          <View class="flex-row items-center gap-1.5">
            <Icon name="LoaderCircle" size={14} tone="muted" class="animate-spin" />
            <Text class="text-xs text-muted">Loading the local capture…</Text>
          </View>
        </If>
        <Text class="font-mono text-[11px] text-muted">
          {props.source || "No source session"}
        </Text>
        <If when={props.error}>
          <Text class="text-xs leading-5 text-danger" role="alert">
            {props.error}
          </Text>
        </If>
        <If when={!props.loading}>
          <View class="flex-row">
            <Button variant="outline" size="sm" onPress={props.onRetry}>
              <Icon name="RefreshCw" size={14} tone="ink" />
              <Text class="text-xs font-medium">Retry capture</Text>
            </Button>
          </View>
        </If>
      </View>
    </Panel>
  );
}

export function StudioWorkbench(props: {
  source: string;
  fieldActions?: StudioFieldAction[];
}) {
  const studio = useStudioWorkbench(() => props.source);
  const showBranches = signal(false);
  const outputTab = signal("preview");
  const panelTab = signal("inspect");
  const fieldActions = () => props.fieldActions ?? DEFAULT_STUDIO_FIELD_ACTIONS;

  const confirmTitle = () => {
    const pending = studio.confirm();
    if (!pending) return "";
    return pending.kind === "fork"
      ? "Create local branch?"
      : `Replace saved view "${pending.name}"?`;
  };

  const confirmDescription = () => {
    const pending = studio.confirm();
    if (!pending) return "";
    if (pending.kind === "fork") {
      return `A new session is written to this device from revision ${revisionLabel(pending.revision)} (${pending.itemCount} item(s)). The parent revision, saved views, and checkpoints stay unchanged. No provider command runs, and nothing is uploaded or shared.`;
    }
    return `The saved head is ${revisionLabel(pending.head)} and this draft is ${revisionLabel(pending.revision)}. Saving moves the named view head to the draft. The previous revision stays addressable in history; other views are unchanged.`;
  };

  const confirmActionLabel = () => {
    const pending = studio.confirm();
    return pending?.kind === "save" ? "Replace head" : "Create branch";
  };

  function confirmPrimary() {
    const pending = studio.confirm();
    if (!pending) return;
    if (pending.kind === "fork") studio.confirmFork();
    else studio.confirmSaveHead();
  }

  return (
    <PageScroll testID="studio-screen">
      <View class="mx-auto w-full max-w-[1500px] gap-4">
        <If when={studio.phase() === "idle"}>
          <StudioLanding />
        </If>
        <If when={studio.phase() === "loading" || studio.phase() === "error"}>
          <CapturePanel
            source={props.source}
            loading={studio.phase() === "loading"}
            error={studio.actionError()}
            onRetry={studio.reload}
          />
        </If>
        <If when={studio.phase() === "ready" ? studio.draft() : null}>
          {(draft) => (
            <View class="gap-4" testID="studio-workbench">
              <StudioDraftHeader
                source={props.source}
                seedRevision={studio.seedRevision()}
                active={studio.active()}
                destinationRevisions={{
                  branch: studio.drafts().branch?.revision,
                  cloud: studio.drafts().cloud?.revision,
                  share: studio.drafts().share?.revision,
                }}
                draftName={draft().name}
                draftRevision={draft().revision}
                viewHead={studio.viewHead()}
                canStep={studio.canStep()}
                canFork={draft().items.length > 0}
                busy={studio.busy()}
                actionError={studio.actionError()}
                notice={studio.notice()}
                branchResult={studio.branchResult()}
                branchesOpen={showBranches()}
                onToggleBranches={() => showBranches.update((open) => !open)}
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

              <View
                role="status"
                accessibilityLiveRegion="polite"
                accessibilityLabel={studio.announce()}
                testID="studio-announce"
              />

              <If when={showBranches()}>
                <StudioBranchBoard
                  source={props.source}
                  active={studio.active()}
                  draftName={draft().name}
                  draftRevision={draft().revision}
                  draftItems={draft().items}
                  busy={studio.busy()}
                  onOpenRevisionResult={studio.openRevisionItems}
                  onRequestForkRevision={studio.requestForkRevision}
                  onRefreshViews={studio.refreshViews}
                />
              </If>

              <View class="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_400px]">
                <View class="min-w-0 gap-4">
                  <StudioSessionStage
                    draft={{
                      destination: studio.active(),
                      source: props.source || "active draft",
                      revision: draft().revision,
                      items: draft().items,
                      selected: normalizeSelection(draft().selected, draft().items.length),
                      focus: draft().focus,
                    }}
                    marks={studio.marks()}
                    panes={studio.panes()}
                    clipboard={studio.clipboard()}
                    pasteAt={studio.currentPasteAt()}
                    busy={studio.busy()}
                    linkPairs={studio.linkPairs()}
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
                    librarySessions={studio.librarySessions()}
                    libraryError={studio.libraryError()}
                    libraryBusy={studio.libraryBusy()}
                    onLoadLibrary={studio.loadLibrary}
                    onAnnounce={studio.setAnnounce}
                  />

                  <Panel>
                    <BaseTabs
                      orientation="horizontal"
                      accessibilityLabel="Output tools"
                      indicatorClass="bottom-0 h-[2px] bg-accent"
                      class="flex-row border-b border-rule"
                    >
                      <Each of={OUTPUT_TABS} key={(tab) => tab.value}>
                        {(tab) => (
                          <Tab
                            testID={`studio-output-${tab().value}`}
                            selected={outputTab() === tab().value}
                            onPress={() => outputTab.set(tab().value)}
                            class="h-11 flex-1 flex-row items-center justify-center gap-1.5 px-3 text-xs font-medium text-muted selected:text-ink"
                          >
                            <Icon
                              name={tab().icon}
                              size={14}
                              tone={outputTab() === tab().value ? "ink" : "muted"}
                            />
                            <Text class="text-xs font-medium">{tab().label}</Text>
                          </Tab>
                        )}
                      </Each>
                    </BaseTabs>
                    <Scroll
                      class={outputTab() === "preview" ? "max-h-[640px] shrink-0" : "hidden"}
                      contentClass="p-4"
                    >
                      <StudioPreview
                        destination={studio.active()}
                        revision={draft().revision}
                        items={draft().items}
                      />
                    </Scroll>
                    <Scroll
                      class={outputTab() === "reader" ? "max-h-[640px] shrink-0" : "hidden"}
                      contentClass="p-4"
                    >
                      <StudioReader
                        items={draft().items}
                        marks={studio.marks()}
                        busy={studio.busy()}
                        onFocusPosition={studio.focusPosition}
                        onToggleFold={(position) => studio.toggleMarkAt(position, "fold")}
                      />
                    </Scroll>
                    <Scroll
                      class={outputTab() === "attachments" ? "max-h-[720px] shrink-0" : "hidden"}
                      contentClass="p-4"
                    >
                      <StudioAttachmentsPanel
                        revision={draft().revision}
                        items={draft().items}
                        source={props.source}
                        busy={studio.busy()}
                        onAttach={studio.attachAttachment}
                        onDetach={studio.detachAttachment}
                      />
                    </Scroll>
                  </Panel>

                  <If when={studio.active() === "cloud"}>
                    <StudioCloudPanel source={props.source} draftRevision={draft().revision} />
                  </If>
                  <If when={studio.active() === "share"}>
                    <StudioSharePanel
                      draftRevision={draft().revision}
                      disclosure={studio.disclosure()}
                      stale={studio.disclosureStale()}
                      includeAttachments={studio.includeDisclosureAttachments()}
                      onIncludeAttachmentsChange={studio.setIncludeDisclosureAttachments}
                      onPreview={studio.previewDisclosure}
                      busy={studio.busy()}
                    />
                  </If>
                </View>

                <View class="min-w-0 gap-4" accessibilityLabel="Studio panels">
                  <Panel>
                    <BaseTabs
                      orientation="horizontal"
                      accessibilityLabel="Studio tools"
                      indicatorClass="bottom-0 h-[2px] bg-accent"
                      class="flex-row border-b border-rule"
                    >
                      <Each of={PANEL_TABS} key={(tab) => tab.value}>
                        {(tab) => (
                          <Tab
                            testID={`studio-panel-${tab().value}`}
                            selected={panelTab() === tab().value}
                            accessibilityLabel={tab().title}
                            onPress={() => panelTab.set(tab().value)}
                            class="flex-1 items-center justify-center px-1 py-2.5 text-xs font-medium text-muted selected:text-ink"
                          >
                            <Text class="text-xs font-medium">{tab().label}</Text>
                          </Tab>
                        )}
                      </Each>
                    </BaseTabs>
                    <View class={panelTab() === "inspect" ? "p-4" : "hidden"}>
                      <StudioInspector
                        item={studio.focusedItem()}
                        position={draft().focus >= 0 ? draft().focus + 1 : 0}
                        itemCount={draft().items.length}
                        revision={draft().revision}
                        busy={studio.busy()}
                        fieldActions={fieldActions()}
                        onReplaceField={studio.replaceFieldText}
                        onMaskFields={studio.maskFields}
                        onRunFieldAction={studio.runFieldAction}
                      />
                    </View>
                    <View class={panelTab() === "marks" ? "p-4" : "hidden"}>
                      <StudioMarksPanel
                        marks={studio.marks()}
                        marksError={studio.marksError()}
                        hasFocusedItem={studio.focusedItem() !== null}
                        focusPosition={draft().focus + 1}
                        focusedMarks={studio.focusedMarks()}
                        pinnedMarks={studio.pinnedMarks()}
                        commentDraft={studio.commentDraft()}
                        revision={draft().revision}
                        busy={studio.busy()}
                        onCommentDraftChange={studio.setCommentDraft}
                        onToggleMark={studio.toggleMark}
                        onAddComment={studio.addComment}
                        onRemoveComment={studio.removeComment}
                        onFocusMark={studio.focusPosition}
                        onKeepPinned={studio.keepPinned}
                      />
                    </View>
                    <View class={panelTab() === "versions" ? "p-4" : "hidden"}>
                      <StudioVersionsPanel
                        views={studio.views()}
                        viewsError={studio.viewsError()}
                        history={studio.history()}
                        historyName={studio.historyName()}
                        historyError={studio.historyError()}
                        checkpoints={studio.checkpoints()}
                        checkpointsError={studio.checkpointsError()}
                        checkpointName={studio.checkpointName()}
                        onCheckpointNameChange={studio.setCheckpointName}
                        onSaveCheckpoint={studio.saveCheckpoint}
                        onRefreshHistory={studio.refreshActiveHistory}
                        onRefreshCheckpoints={studio.refreshCheckpoints}
                        onLoadView={studio.loadView}
                        onLoadRevision={studio.loadRevision}
                        onLoadCheckpoint={studio.loadCheckpoint}
                        diffResult={studio.diffResult()}
                        diffStale={studio.diffStale()}
                        canDiff={studio.canDiff()}
                        diffDisabledTitle={
                          studio.viewHead()
                            ? "Compare the saved head with the current draft"
                            : "Save a named version before comparing"
                        }
                        onPreviewDiff={studio.previewDiff}
                        busy={studio.busy()}
                      />
                    </View>
                    <View class={panelTab() === "compose" ? "p-4" : "hidden"}>
                      <StudioComposePanel
                        active={studio.active()}
                        composeParts={studio.composeParts()}
                        composeInput={studio.composeInput()}
                        onComposeInputChange={studio.setComposeInput}
                        onAddComposeSource={studio.addComposeSource}
                        onAddActiveRevision={studio.addActiveRevision}
                        activeDraftAvailable={Boolean(draft())}
                        options={studio.panes().map((pane) => ({
                          source: pane.source,
                          revision: pane.revision,
                          itemCount: pane.items.length,
                        }))}
                        onAddOption={studio.addPaneToCompose}
                        onMovePart={studio.moveComposePart}
                        onRemovePart={studio.removeComposePart}
                        onCompose={studio.composeDraft}
                        busy={studio.busy()}
                      />
                    </View>
                    <View class={panelTab() === "context" ? "p-4" : "hidden"}>
                      <StudioContextPanel
                        contextBudget={studio.contextBudget()}
                        onContextBudgetChange={studio.setContextBudget}
                        contextPreview={studio.contextPreview()}
                        stale={studio.contextStale()}
                        busy={studio.busy()}
                        onPreviewContext={studio.previewContext}
                      />
                    </View>
                  </Panel>
                </View>
              </View>
            </View>
          )}
        </If>

        <Modal
          open={studio.confirm() !== null}
          title={confirmTitle()}
          description={confirmDescription()}
          role={studio.confirm()?.kind === "save" ? "alertdialog" : "dialog"}
          onOpenChange={(open) => {
            if (!open) studio.cancelConfirm();
          }}
          footer={
            <View class="flex-row gap-2">
              <Button variant="outline" onPress={studio.cancelConfirm}>
                <Text class="text-xs font-medium">Cancel</Text>
              </Button>
              <Button
                variant="primary"
                disabled={studio.busy()}
                busy={studio.busy()}
                onPress={confirmPrimary}
              >
                <Text class="text-xs font-medium">{confirmActionLabel()}</Text>
              </Button>
            </View>
          }
        />
        <StudioFieldActionDialog
          pending={studio.pendingFieldAction()}
          busy={studio.busy()}
          onCancel={studio.cancelFieldAction}
          onConfirm={studio.confirmFieldAction}
        />
      </View>
    </PageScroll>
  );
}
