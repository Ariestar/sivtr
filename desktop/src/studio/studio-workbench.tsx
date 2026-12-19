import { effect, keymap, Scroll, signal, Text, View, windowSize } from "nsh";
import { ResizablePanel, ResizablePanelGroup, Tab, Tabs as BaseTabs } from "nsh/base";
import { revisionLabel } from "../lib/studio";
import { DEFAULT_STUDIO_FIELD_ACTIONS } from "../lib/studio-field-actions";
import {
  normalizeSelection,
  type StudioFieldAction,
} from "../lib/studio-editor";
import { cn } from "../lib/utils";
import { Button } from "../ui/button";
import { Modal } from "../ui/dialog";
import { Icon, type IconName } from "../ui/icon";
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
import { useStudioWorkbench, type StudioWorkbenchStore } from "./use-studio-workbench";
import type { Draft } from "./studio-workbench-state";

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
    <View class="mx-auto w-full max-w-[560px] gap-3 py-16" testID="studio-capture-panel">
      <View class="flex-row items-center gap-2">
        <If
          when={props.loading}
          else={<Icon name="TriangleAlert" size={16} tone="danger" />}
        >
          <Icon name="LoaderCircle" size={16} tone="muted" class="animate-spin" />
        </If>
        <Text class="text-[15px] font-semibold text-ink">
          {props.loading ? "Capturing session" : "Studio could not open this session"}
        </Text>
      </View>
      <Text class="text-[13px] leading-5 text-muted">
        {props.loading
          ? "Loading the local capture. Nothing leaves this device."
          : "The capture could not be read from the local archive."}
      </Text>
      <Text class="font-mono text-[11px] text-muted">{props.source || "No source session"}</Text>
      <If when={props.error}>
        {(error) => (
          <Text class="text-[12px] leading-5 text-danger" role="alert">
            {error()}
          </Text>
        )}
      </If>
      <If when={!props.loading}>
        <View class="flex-row">
          <Button variant="outline" size="sm" onPress={props.onRetry}>
            <Icon name="RefreshCw" size={14} tone="ink" />
            <Text class="text-[12px] font-medium">Retry capture</Text>
          </Button>
        </View>
      </If>
    </View>
  );
}

/** Editor canvas: the draft item list, panes and the internal clipboard. */
function DraftStage(props: {
  studio: StudioWorkbenchStore;
  draft: Draft;
  source: string;
  class?: string;
}) {
  return (
    <StudioSessionStage
      draft={{
        destination: props.studio.active(),
        source: props.source || "active draft",
        revision: props.draft.revision,
        items: props.draft.items,
        selected: normalizeSelection(props.draft.selected, props.draft.items.length),
        focus: props.draft.focus,
      }}
      marks={props.studio.marks()}
      panes={props.studio.panes()}
      clipboard={props.studio.clipboard()}
      pasteAt={props.studio.currentPasteAt()}
      busy={props.studio.busy()}
      linkPairs={props.studio.linkPairs()}
      onLinkPairsChange={props.studio.setLinkPairs}
      onDraftStateChange={props.studio.handleDraftStateChange}
      onDraftReorder={props.studio.reorderDraft}
      onDraftKeep={() => props.studio.applySelection("keep")}
      onDraftExclude={() => props.studio.applySelection("exclude")}
      onDraftCopy={props.studio.copyDraftSelection}
      onDraftCut={props.studio.cutDraftSelection}
      onPaneStateChange={props.studio.updatePaneState}
      onRemovePane={props.studio.removePane}
      onAddPane={props.studio.addPane}
      onCopyPane={props.studio.copyPane}
      onAddPaneToCompose={props.studio.addPaneRevisionToCompose}
      onPasteAtChange={props.studio.changePasteAt}
      onPaste={props.studio.pasteClipboard}
      onClearClipboard={props.studio.clearClipboard}
      librarySessions={props.studio.librarySessions()}
      libraryError={props.studio.libraryError()}
      libraryBusy={props.studio.libraryBusy()}
      onLoadLibrary={props.studio.loadLibrary}
      onAnnounce={props.studio.setAnnounce}
      class={props.class}
    />
  );
}

function OutputTools(props: {
  studio: StudioWorkbenchStore;
  draft: Draft;
  source: string;
  tab: string;
  onTabChange: (value: string) => void;
}) {
  return (
    <View class="min-h-0 min-w-0 flex-1 flex-col" testID="studio-output">
      <BaseTabs
        orientation="horizontal"
        accessibilityLabel="Output tools"
        indicatorClass="bottom-0 h-[2px] bg-ink"
        class="shrink-0 flex-row border-b border-rule"
      >
        <Each of={OUTPUT_TABS} key={(tab) => tab.value}>
          {(tab) => (
            <Tab
              testID={`studio-output-${tab().value}`}
              selected={props.tab === tab().value}
              onPress={() => props.onTabChange(tab().value)}
              class="h-9 flex-1 flex-row items-center justify-center gap-1.5 px-3 text-[12px] font-medium text-muted selected:text-ink"
            >
              <Icon
                name={tab().icon}
                size={13}
                tone={props.tab === tab().value ? "ink" : "muted"}
              />
              <Text class="text-[12px] font-medium">{tab().label}</Text>
            </Tab>
          )}
        </Each>
      </BaseTabs>
      <Scroll
        class={props.tab === "preview" ? "min-h-0 flex-1" : "hidden"}
        contentClass="px-4 py-3"
      >
        <StudioPreview
          destination={props.studio.active()}
          revision={props.draft.revision}
          items={props.draft.items}
        />
      </Scroll>
      <Scroll
        class={props.tab === "reader" ? "min-h-0 flex-1" : "hidden"}
        contentClass="px-4 py-3"
      >
        <StudioReader
          items={props.draft.items}
          marks={props.studio.marks()}
          busy={props.studio.busy()}
          onFocusPosition={props.studio.focusPosition}
          onToggleFold={(position) => props.studio.toggleMarkAt(position, "fold")}
        />
      </Scroll>
      <Scroll
        class={props.tab === "attachments" ? "min-h-0 flex-1" : "hidden"}
        contentClass="px-4 py-3"
      >
        <StudioAttachmentsPanel
          revision={props.draft.revision}
          items={props.draft.items}
          source={props.source}
          busy={props.studio.busy()}
          onAttach={props.studio.attachAttachment}
          onDetach={props.studio.detachAttachment}
        />
      </Scroll>
    </View>
  );
}

/** Branch output or the active destination workflow (Cloud / Share). */
function DestinationArea(props: {
  studio: StudioWorkbenchStore;
  draft: Draft;
  source: string;
  outputTab: string;
  onOutputTabChange: (value: string) => void;
}) {
  return (
    <If
      when={props.studio.active() === "cloud"}
      else={
        <If
          when={props.studio.active() === "share"}
          else={
            <OutputTools
              studio={props.studio}
              draft={props.draft}
              source={props.source}
              tab={props.outputTab}
              onTabChange={props.onOutputTabChange}
            />
          }
        >
          <Scroll class="min-h-0 min-w-0 flex-1" contentClass="px-4 py-3">
            <StudioSharePanel
              draftRevision={props.draft.revision}
              disclosure={props.studio.disclosure()}
              stale={props.studio.disclosureStale()}
              includeAttachments={props.studio.includeDisclosureAttachments()}
              onIncludeAttachmentsChange={props.studio.setIncludeDisclosureAttachments}
              onPreview={props.studio.previewDisclosure}
              busy={props.studio.busy()}
            />
          </Scroll>
        </If>
      }
    >
      <Scroll class="min-h-0 min-w-0 flex-1" contentClass="px-4 py-3">
        <StudioCloudPanel source={props.source} draftRevision={props.draft.revision} />
      </Scroll>
    </If>
  );
}

/** Right-hand inspector tabs over the active draft. */
function InspectorPane(props: {
  studio: StudioWorkbenchStore;
  draft: Draft;
  fieldActions: StudioFieldAction[];
  tab: string;
  onTabChange: (value: string) => void;
}) {
  return (
    <View
      class="min-h-0 min-w-0 flex-1 flex-col bg-background"
      accessibilityLabel="Studio panels"
    >
      <BaseTabs
        orientation="horizontal"
        accessibilityLabel="Studio tools"
        indicatorClass="bottom-0 h-[2px] bg-ink"
        class="shrink-0 flex-row border-b border-rule"
      >
        <Each of={PANEL_TABS} key={(tab) => tab.value}>
          {(tab) => (
            <Tab
              testID={`studio-panel-${tab().value}`}
              selected={props.tab === tab().value}
              accessibilityLabel={tab().title}
              onPress={() => props.onTabChange(tab().value)}
              class="h-9 flex-1 items-center justify-center px-1 text-[12px] font-medium text-muted selected:text-ink"
            >
              <Text class="text-[12px] font-medium">{tab().label}</Text>
            </Tab>
          )}
        </Each>
      </BaseTabs>
      <View class={props.tab === "inspect" ? "min-h-0 flex-1" : "hidden"}>
        <Scroll class="min-h-0 flex-1" contentClass="px-4 py-3">
          <StudioInspector
            item={props.studio.focusedItem()}
            position={props.draft.focus >= 0 ? props.draft.focus + 1 : 0}
            itemCount={props.draft.items.length}
            revision={props.draft.revision}
            busy={props.studio.busy()}
            fieldActions={props.fieldActions}
            onReplaceField={props.studio.replaceFieldText}
            onMaskFields={props.studio.maskFields}
            onRunFieldAction={props.studio.runFieldAction}
          />
        </Scroll>
      </View>
      <View class={props.tab === "marks" ? "min-h-0 flex-1" : "hidden"}>
        <Scroll class="min-h-0 flex-1" contentClass="px-4 py-3">
          <StudioMarksPanel
            marks={props.studio.marks()}
            marksError={props.studio.marksError()}
            hasFocusedItem={props.studio.focusedItem() !== null}
            focusPosition={props.draft.focus + 1}
            focusedMarks={props.studio.focusedMarks()}
            pinnedMarks={props.studio.pinnedMarks()}
            commentDraft={props.studio.commentDraft()}
            revision={props.draft.revision}
            busy={props.studio.busy()}
            onCommentDraftChange={props.studio.setCommentDraft}
            onToggleMark={props.studio.toggleMark}
            onAddComment={props.studio.addComment}
            onRemoveComment={props.studio.removeComment}
            onFocusMark={props.studio.focusPosition}
            onKeepPinned={props.studio.keepPinned}
          />
        </Scroll>
      </View>
      <View class={props.tab === "versions" ? "min-h-0 flex-1" : "hidden"}>
        <Scroll class="min-h-0 flex-1" contentClass="px-4 py-3">
          <StudioVersionsPanel
            views={props.studio.views()}
            viewsError={props.studio.viewsError()}
            history={props.studio.history()}
            historyName={props.studio.historyName()}
            historyError={props.studio.historyError()}
            checkpoints={props.studio.checkpoints()}
            checkpointsError={props.studio.checkpointsError()}
            checkpointName={props.studio.checkpointName()}
            onCheckpointNameChange={props.studio.setCheckpointName}
            onSaveCheckpoint={props.studio.saveCheckpoint}
            onRefreshHistory={props.studio.refreshActiveHistory}
            onRefreshCheckpoints={props.studio.refreshCheckpoints}
            onLoadView={props.studio.loadView}
            onLoadRevision={props.studio.loadRevision}
            onLoadCheckpoint={props.studio.loadCheckpoint}
            diffResult={props.studio.diffResult()}
            diffStale={props.studio.diffStale()}
            canDiff={props.studio.canDiff()}
            diffDisabledTitle={
              props.studio.viewHead()
                ? "Compare the saved head with the current draft"
                : "Save a named version before comparing"
            }
            onPreviewDiff={props.studio.previewDiff}
            busy={props.studio.busy()}
          />
        </Scroll>
      </View>
      <View class={props.tab === "compose" ? "min-h-0 flex-1" : "hidden"}>
        <Scroll class="min-h-0 flex-1" contentClass="px-4 py-3">
          <StudioComposePanel
            active={props.studio.active()}
            composeParts={props.studio.composeParts()}
            composeInput={props.studio.composeInput()}
            onComposeInputChange={props.studio.setComposeInput}
            onAddComposeSource={props.studio.addComposeSource}
            onAddActiveRevision={props.studio.addActiveRevision}
            activeDraftAvailable={true}
            options={props.studio.panes().map((pane) => ({
              source: pane.source,
              revision: pane.revision,
              itemCount: pane.items.length,
            }))}
            onAddOption={props.studio.addPaneToCompose}
            onMovePart={props.studio.moveComposePart}
            onRemovePart={props.studio.removeComposePart}
            onCompose={props.studio.composeDraft}
            busy={props.studio.busy()}
          />
        </Scroll>
      </View>
      <View class={props.tab === "context" ? "min-h-0 flex-1" : "hidden"}>
        <Scroll class="min-h-0 flex-1" contentClass="px-4 py-3">
          <StudioContextPanel
            contextBudget={props.studio.contextBudget()}
            onContextBudgetChange={props.studio.setContextBudget}
            contextPreview={props.studio.contextPreview()}
            stale={props.studio.contextStale()}
            busy={props.studio.busy()}
            onPreviewContext={props.studio.previewContext}
          />
        </Scroll>
      </View>
    </View>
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
  const inspectorWidth = signal(380);
  const wide = () => windowSize().width >= 1150;
  const fieldActions = () => props.fieldActions ?? DEFAULT_STUDIO_FIELD_ACTIONS;

  // Studio-scoped editor shortcuts. Text editing keeps native undo/redo; the
  // draft history binds only while no input is editing.
  effect(() => {
    if (
      studio.phase() !== "ready"
      || showBranches()
      || studio.confirm() !== null
      || studio.pendingFieldAction() !== null
    ) return;
    const dispose = keymap.bind(
      {
        "mod+s": () => studio.requestSaveVersion(),
        "mod+z": () => studio.historyStep("undo"),
        "mod+y": () => studio.historyStep("redo"),
        "mod+shift+z": () => studio.historyStep("redo"),
      },
      { when: "notEditing" },
    );
    return dispose;
  });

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
    <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="studio-screen">
      <If when={studio.phase() === "idle"}>
        <Scroll class="min-h-0 flex-1" contentClass="px-4 py-6 md:px-6">
          <StudioLanding />
        </Scroll>
      </If>

      <If when={studio.phase() === "loading" || studio.phase() === "error"}>
        <Scroll class="min-h-0 flex-1" contentClass="px-4">
          <CapturePanel
            source={props.source}
            loading={studio.phase() === "loading"}
            error={studio.actionError()}
            onRetry={studio.reload}
          />
        </Scroll>
      </If>

      <If when={studio.phase() === "ready" ? studio.draft() : null}>
        {(draft) => (
          <>
            <StudioDraftHeader
              source={props.source}
              seedRevision={studio.seedRevision()}
              active={studio.active()}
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

            <If
              when={showBranches()}
              else={
                <If
                  when={wide()}
                  else={
                    <Scroll class="min-h-0 flex-1" contentClass="px-4 py-4">
                      <View class="gap-5">
                        <View class="h-[540px] min-h-0 flex-col">
                          <DraftStage
                            studio={studio}
                            draft={draft()}
                            source={props.source}
                            class="min-h-0 flex-1"
                          />
                        </View>
                        <View
                          class={cn(
                            "min-h-0 flex-col border-t border-rule pt-3",
                            studio.active() === "branch" ? "h-[380px]" : "h-[520px]",
                          )}
                        >
                          <DestinationArea
                            studio={studio}
                            draft={draft()}
                            source={props.source}
                            outputTab={outputTab()}
                            onOutputTabChange={outputTab.set}
                          />
                        </View>
                        <View class="h-[520px] min-h-0 flex-col border-t border-rule pt-3">
                          <InspectorPane
                            studio={studio}
                            draft={draft()}
                            fieldActions={fieldActions()}
                            tab={panelTab()}
                            onTabChange={panelTab.set}
                          />
                        </View>
                      </View>
                    </Scroll>
                  }
                >
                  <ResizablePanelGroup
                    axis="horizontal"
                    class="flex-1 min-h-0 min-w-0"
                    handleClass="bg-rule"
                    handleThumbClass="h-5 w-[3px] rounded-full bg-muted opacity-0 group-hover:opacity-40 transition"
                    handleAccessibilityLabel="Resize Studio inspector"
                  >
                    <ResizablePanel minSize={440}>
                      <View class="min-h-0 min-w-0 flex-1 flex-col bg-background">
                        <DraftStage
                          studio={studio}
                          draft={draft()}
                          source={props.source}
                          class="min-h-0 flex-1"
                        />
                        <View
                          class={cn(
                            "min-h-0 flex-col border-t border-rule",
                            studio.active() === "branch" ? "h-[300px] shrink-0" : "flex-1",
                          )}
                        >
                          <DestinationArea
                            studio={studio}
                            draft={draft()}
                            source={props.source}
                            outputTab={outputTab()}
                            onOutputTabChange={outputTab.set}
                          />
                        </View>
                      </View>
                    </ResizablePanel>
                    <ResizablePanel
                      size={inspectorWidth()}
                      minSize={300}
                      maxSize={520}
                      onResize={({ size }) => inspectorWidth.set(size)}
                    >
                      <View class="min-h-0 min-w-0 flex-1 flex-col bg-background">
                        <InspectorPane
                          studio={studio}
                          draft={draft()}
                          fieldActions={fieldActions()}
                          tab={panelTab()}
                          onTabChange={panelTab.set}
                        />
                      </View>
                    </ResizablePanel>
                  </ResizablePanelGroup>
                </If>
              }
            >
              <Scroll class="min-h-0 flex-1" contentClass="px-4 py-4 md:px-5">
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
              </Scroll>
            </If>
          </>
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
              <Text class="text-[13px] font-medium">Cancel</Text>
            </Button>
            <Button
              variant="primary"
              disabled={studio.busy()}
              busy={studio.busy()}
              onPress={confirmPrimary}
            >
              <Text class="text-[13px] font-medium">{confirmActionLabel()}</Text>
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
  );
}