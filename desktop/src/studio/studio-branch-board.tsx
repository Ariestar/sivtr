import {
  computed,
  effect,
  keymap,
  linkedSignal,
  Scroll,
  signal,
  Text,
  untracked,
  View,
  type KeyEvent,
  type ScrollRef,
  type ViewRef,
} from "nsh";
import {
  revisionLabel,
  studioApi,
  type StudioDestination,
  type StudioItem,
  type StudioItems,
  type StudioView,
} from "../lib/studio";
import { allPositions, normalizeSelection } from "../lib/studio-editor";
import {
  branchEdgeSummary,
  branchNodeTitle,
  compareForkPoints,
  compareForkSummary,
  compareSourceChanges,
  describeInsertPosition,
  describeSelector,
  diffSummary,
  graphFocusForNode,
  graphKeyIntent,
  isMergePreviewCurrent,
  layoutBranchGraph,
  parseInsertPosition,
  relationshipLabel,
  validateMergeSelection,
  validateVersionName,
  versionSelectorForNode,
  workspaceSelectorForLink,
  type StudioBranchCompare,
  type StudioBranchGraph,
  type StudioBranchGraphRequest,
  type StudioBranchMerge,
  type StudioBranchWorkspaceLink,
  type StudioBranchWorkspaceLinkResult,
  type StudioBranchWorkspaceList,
  type StudioBranchWorkspaceRequest,
  type StudioBranchWorkspaceUnlinkResult,
} from "../lib/studio-branch";
import { cn } from "../lib/utils";
import { Badge } from "../ui/badge";
import { Button, IconButton } from "../ui/button";
import { TextInput } from "../ui/input";
import { Icon } from "../ui/icon";
import { Select } from "../ui/select";
import { StudioDiffView } from "./studio-diff-view";
import { StudioItemList } from "./studio-item-list";
import { ErrorNote, NoticeNote, SectionLabel, Tip, WarnNote } from "./studio-parts";
import { defaultMergeInsertAt, errorMessage } from "./studio-workbench-state";

export type StudioBranchBoardProps = {
  source: string;
  active: StudioDestination;
  draftName: string;
  draftRevision: string;
  draftItems: StudioItem[];
  busy: boolean;
  onOpenRevisionResult: (revision: string, items: StudioItem[]) => void;
  onRequestForkRevision: (revision: string, itemCount: number) => void;
  onRefreshViews: () => void;
};

const MAX_LISTED_REFS = 20;
const GRAPH_CAPTURE_KEYS = ["up", "down", "home", "end", "enter", "space", "j", "k", "escape"];

export function StudioBranchBoard(props: StudioBranchBoardProps) {
  const announce = signal("");
  const graph = signal<StudioBranchGraph | null>(null);
  const graphError = signal<string | null>(null);
  const graphBusy = signal(false);
  const graphFocus = signal<string | null>(null);
  const selectedNodeId = signal<string | null>(null);
  const graphFocusIndexSource = signal(0);
  let graphSeq = 0;
  const nodeRefs = new Map<string, ViewRef>();

  const compareLeft = signal<string | null>(null);
  const compareRight = signal<string | null>(null);
  const compareResult = signal<{ left: string; right: string; result: StudioBranchCompare } | null>(null);
  const compareError = signal<string | null>(null);
  const compareBusy = signal(false);
  let compareSeq = 0;

  const donorNodeId = signal<string | null>(null);
  const donorTitle = signal<string | null>(null);
  const donorRevision = signal<string | null>(null);
  const donorItems = signal<StudioItem[]>([]);
  const donorError = signal<string | null>(null);
  const donorBusy = signal(false);
  let donorSeq = 0;
  const mergeSelected = signal<number[]>([]);
  const mergeFocus = signal(-1);
  const insertAt = linkedSignal(() => {
    props.draftRevision;
    props.draftItems.length;
    return defaultMergeInsertAt(props.draftItems.length);
  });
  const preview = signal<{ key: string; result: StudioBranchMerge } | null>(null);
  const mergeResult = signal<StudioBranchMerge | null>(null);
  const mergeError = signal<string | null>(null);
  const mergeNotice = signal<string | null>(null);
  const mergeBusy = signal(false);
  let mergeSeq = 0;
  const versionName = signal("");
  const saveConfirm = signal<{ name: string; head: string } | null>(null);
  const saveBusy = signal(false);
  const saveError = signal<string | null>(null);
  const saveMessage = signal<string | null>(null);

  const workspaceTarget = signal<string | null>(null);
  const workspaceLinks = signal<StudioBranchWorkspaceLink[] | null>(null);
  const workspaceCount = signal(0);
  const workspaceScope = signal<"all" | "target">("all");
  const workspaceError = signal<string | null>(null);
  const workspaceNotice = signal<string | null>(null);
  const workspaceBusy = signal(false);
  const checkpointInput = signal("");
  let workspaceSeq = 0;
  let workspacePanelNode: ViewRef | null = null;
  let graphListRef: ScrollRef | null = null;
  const graphListFocused = signal(false);

  const graphNodes = computed(() => graph()?.nodes ?? []);
  const nodeById = computed(() => new Map(graphNodes().map((node) => [node.id, node])));
  const layout = computed(() => {
    const current = graph();
    return current ? layoutBranchGraph(current) : null;
  });
  const visibleNodes = computed(() => layout()?.nodes ?? []);
  const graphFocusIndex = computed(() => {
    const count = visibleNodes().length;
    if (count === 0) return 0;
    return Math.min(Math.max(graphFocusIndexSource(), 0), count - 1);
  });
  const selectedNode = computed(() => {
    const id = selectedNodeId();
    return id ? nodeById().get(id) ?? null : null;
  });
  const selectedSelector = computed(() => {
    const node = selectedNode();
    return node ? versionSelectorForNode(node) : null;
  });
  const selectedFocus = computed(() => {
    const node = selectedNode();
    return node ? graphFocusForNode(node) : null;
  });
  const compareStale = computed(() => {
    const result = compareResult();
    return Boolean(result && (result.left !== compareLeft() || result.right !== compareRight()));
  });
  const effectiveWorkspaceTarget = computed(
    () => workspaceTarget() ?? `revision:${props.draftRevision}`,
  );
  const donorOptions = computed(() =>
    graphNodes().filter(
      (node) =>
        typeof node.revision === "string"
        && node.revision.length > 0
        && (node.kind === "branch" || node.kind === "revision"),
    ),
  );
  const donorMissingFromOptions = computed(() => {
    const id = donorNodeId();
    return Boolean(id && !donorOptions().some((node) => node.id === id));
  });
  const donorSelectOptions = computed(() => {
    const options: { value: string; title: string }[] = [{ value: "", title: "Select donor…" }];
    const id = donorNodeId();
    if (donorMissingFromOptions() && id) {
      options.push({ value: id, title: donorTitle() ?? id });
    }
    for (const node of donorOptions()) {
      options.push({
        value: node.id,
        title: `${branchNodeTitle(node)} · ${revisionLabel(node.revision ?? "")}`,
      });
    }
    return options;
  });
  const compare = computed(() => compareResult()?.result ?? null);
  const forkPoints = computed(() => {
    const current = compare();
    return current ? compareForkPoints(current) : [];
  });
  const forkPointLabel = computed(() => {
    const current = compare();
    return current ? compareForkSummary(current) : "";
  });
  const changedSources = computed(() => {
    const current = compare();
    return current ? compareSourceChanges(current) : [];
  });
  const insertNumber = computed(() => parseInsertPosition(insertAt(), props.draftItems.length));
  const currentMerge = computed(() => {
    const donor = donorRevision();
    const items = donorItems();
    if (!donor || items.length === 0) return null;
    return validateMergeSelection({
      baseRevision: props.draftRevision,
      donorRevision: donor,
      baseItemCount: props.draftItems.length,
      donorItemCount: items.length,
      selected: mergeSelected(),
      at: insertNumber() ?? Number.NaN,
    });
  });
  const currentMergeKey = computed(() => {
    const merge = currentMerge();
    return merge?.ok ? merge.key : null;
  });
  const previewStale = computed(() => {
    const current = preview();
    return Boolean(current && !isMergePreviewCurrent(current, currentMergeKey()));
  });
  const mergeSelectionError = computed(() => {
    const merge = currentMerge();
    return merge && !merge.ok ? merge.error : null;
  });

  function labelForNodeId(id: string): string {
    const node = nodeById().get(id);
    return node ? branchNodeTitle(node) : id;
  }

  function selectorLabel(selector: string): string {
    return describeSelector(selector, graphNodes());
  }

  async function loadGraphState(
    focus?: { branch?: string; revision?: string } | null,
    focusLabel?: string,
  ): Promise<void> {
    const seq = ++graphSeq;
    graphBusy.set(true);
    graphError.set(null);
    try {
      const payload: StudioBranchGraphRequest = {
        op: "branch_graph",
        ...(focus ?? {}),
      };
      const result = await studioApi<StudioBranchGraph>(payload);
      if (seq !== graphSeq) return;
      graph.set(result);
      graphFocus.set(focus ? (focusLabel ?? result.focus ?? "focused component") : null);
      selectedNodeId.update((current) => {
        if (current && result.nodes.some((node) => node.id === current)) return current;
        const first = result.nodes[0];
        return first ? first.id : null;
      });
      announce.set(
        `Loaded branch graph: ${result.nodes.length} node(s), ${result.edges.length} edge(s)${focus ? " in focused component" : ""}.`,
      );
    } catch (cause) {
      if (seq !== graphSeq) return;
      graphError.set(errorMessage(cause, "Could not load the branch graph"));
    } finally {
      if (seq === graphSeq) graphBusy.set(false);
    }
  }

  async function loadWorkspaceState(
    scope: "all" | "target",
    targetOverride?: string,
  ): Promise<void> {
    const seq = ++workspaceSeq;
    const target = targetOverride ?? effectiveWorkspaceTarget();
    workspaceBusy.set(true);
    workspaceError.set(null);
    try {
      const payload: StudioBranchWorkspaceRequest = scope === "all"
        ? { op: "branch_workspace", action: "list" }
        : { op: "branch_workspace", action: "list", target };
      const result = await studioApi<StudioBranchWorkspaceList>(payload);
      if (seq !== workspaceSeq) return;
      workspaceLinks.set(result.links);
      workspaceCount.set(result.count);
      workspaceScope.set(scope);
    } catch (cause) {
      if (seq !== workspaceSeq) return;
      workspaceError.set(errorMessage(cause, "Could not list workspace checkpoints"));
    } finally {
      if (seq === workspaceSeq) workspaceBusy.set(false);
    }
  }

  effect(() => {
    props.source;
    let active = true;
    let graphToken = graphSeq;
    let workspaceToken = workspaceSeq;
    queueMicrotask(() => {
      if (!active) return;
      untracked(() => {
        void loadGraphState();
        void loadWorkspaceState("all");
      });
      graphToken = graphSeq;
      workspaceToken = workspaceSeq;
    });
    return () => {
      active = false;
      if (graphSeq === graphToken) graphSeq += 1;
      if (workspaceSeq === workspaceToken) workspaceSeq += 1;
    };
  });

  effect(() => {
    const index = graphFocusIndex();
    const node = visibleNodes()[index];
    if (!node) return;
    const element = nodeRefs.get(node.id);
    element?.reveal({ vertical: "nearest" });
  });

  function selectNode(nodeId: string) {
    selectedNodeId.set(nodeId);
    const index = visibleNodes().findIndex((node) => node.id === nodeId);
    if (index >= 0) graphFocusIndexSource.set(index);
    const node = nodeById().get(nodeId);
    if (node) announce.set(`Selected ${branchNodeTitle(node)}.`);
    graphListRef?.focus();
  }

  function applyGraphKey(
    key: string,
    modifiers: { shiftKey?: boolean; ctrlKey?: boolean; metaKey?: boolean; altKey?: boolean } = {},
  ) {
    const intent = graphKeyIntent({
      key,
      shiftKey: modifiers.shiftKey ?? false,
      ctrlKey: modifiers.ctrlKey ?? false,
      metaKey: modifiers.metaKey ?? false,
      altKey: modifiers.altKey ?? false,
      count: visibleNodes().length,
      focus: graphFocusIndex(),
    });
    if (!intent) return;
    if (intent.type === "focus") {
      graphFocusIndexSource.set(intent.index);
      const node = visibleNodes()[intent.index];
      if (node) announce.set(`Graph focus: ${branchNodeTitle(node)}.`);
      return;
    }
    if (intent.type === "select") {
      const node = visibleNodes()[intent.index];
      if (node) selectNode(node.id);
      return;
    }
    if (intent.type === "clear") {
      graphFocusIndexSource.set(0);
      announce.set("Cleared graph focus.");
    }
  }

  function handleGraphKeyDown(event: KeyEvent) {
    if (event.defaultPrevented) return;
    applyGraphKey(event.key, {
      shiftKey: event.modifiers.shift,
      ctrlKey: event.modifiers.control,
      metaKey: event.modifiers.platform,
      altKey: event.modifiers.alt,
    });
  }

  // Graph listbox keys through the app keymap while the list has focus, so
  // Arrow/j/k, Home/End, Enter/Space and Escape work on every NSH host.
  effect(() => {
    if (!graphListFocused()) return;
    const press = (key: string) => () => applyGraphKey(key);
    const unbind = keymap.bind(
      {
        "up": press("ArrowUp"),
        "k": press("k"),
        "down": press("ArrowDown"),
        "j": press("j"),
        "home": press("Home"),
        "end": press("End"),
        "enter": press("Enter"),
        "space": press(" "),
        "escape": press("Escape"),
      },
      { when: "notEditing", forFocus: true },
    );
    return () => unbind();
  });

  function setCompareSide(side: "left" | "right", selector: string) {
    if (side === "left") compareLeft.set(selector);
    else compareRight.set(selector);
    compareError.set(null);
    announce.set(
      `Set ${side} side to ${selectorLabel(selector)}. Choose the other side and run Compare.`,
    );
  }

  function swapCompareSides() {
    const left = compareLeft();
    const right = compareRight();
    compareLeft.set(right);
    compareRight.set(left);
    compareError.set(null);
  }

  function clearCompare() {
    compareSeq += 1;
    compareLeft.set(null);
    compareRight.set(null);
    compareResult.set(null);
    compareError.set(null);
    compareBusy.set(false);
  }

  async function runCompare() {
    const left = compareLeft();
    const right = compareRight();
    if (!left || !right || compareBusy()) return;
    const seq = ++compareSeq;
    compareBusy.set(true);
    compareError.set(null);
    try {
      const result = await studioApi<StudioBranchCompare>({
        op: "branch_compare",
        left,
        right,
      });
      if (seq !== compareSeq) return;
      compareResult.set({ left, right, result });
      announce.set(
        `Compared ${selectorLabel(left)} with ${selectorLabel(right)}: ${relationshipLabel(result.relationship)}.`,
      );
    } catch (cause) {
      if (seq !== compareSeq) return;
      compareError.set(errorMessage(cause, "Could not compare these branches"));
    } finally {
      if (seq === compareSeq) compareBusy.set(false);
    }
  }

  async function loadDonor(nodeId: string | null) {
    const seq = ++donorSeq;
    donorNodeId.set(nodeId);
    mergeError.set(null);
    donorError.set(null);
    mergeNotice.set(null);
    preview.set(null);
    mergeSelected.set([]);
    mergeFocus.set(-1);
    if (!nodeId) {
      donorTitle.set(null);
      donorRevision.set(null);
      donorItems.set([]);
      donorBusy.set(false);
      return;
    }
    const node = nodeById().get(nodeId) ?? null;
    if (!node || !node.revision) {
      donorTitle.set(node ? branchNodeTitle(node) : null);
      donorRevision.set(null);
      donorItems.set([]);
      donorError.set("The selected node has no immutable revision to merge from.");
      return;
    }
    const revision = node.revision;
    donorTitle.set(branchNodeTitle(node));
    donorRevision.set(revision);
    donorItems.set([]);
    donorBusy.set(true);
    try {
      const result = await studioApi<StudioItems>({ op: "show", revision });
      if (seq !== donorSeq) return;
      donorItems.set(result.items);
      mergeFocus.set(result.items.length > 0 ? 0 : -1);
      announce.set(
        `Loaded ${result.items.length} donor turn(s) from ${revisionLabel(revision)}. Select exact turns to merge.`,
      );
    } catch (cause) {
      if (seq !== donorSeq) return;
      donorError.set(errorMessage(cause, "Could not load the donor revision"));
    } finally {
      if (seq === donorSeq) donorBusy.set(false);
    }
  }

  async function previewMerge() {
    if (mergeBusy() || props.busy) return;
    const merge = currentMerge();
    if (!merge) {
      mergeError.set("Choose a donor branch or revision and load its turns first.");
      return;
    }
    if (!merge.ok) {
      mergeError.set(merge.error);
      return;
    }
    const plan = merge;
    const seq = ++mergeSeq;
    mergeBusy.set(true);
    mergeError.set(null);
    mergeNotice.set(null);
    try {
      const result = await studioApi<StudioBranchMerge>({
        op: "branch_merge",
        base: plan.baseRevision,
        sources: [{ revision: plan.donorRevision, indices: plan.indices, at: plan.at }],
        preview: true,
      });
      if (seq !== mergeSeq) return;
      if (result.base.revision !== plan.baseRevision) {
        mergeError.set("The daemon resolved a different base revision; preview discarded.");
        return;
      }
      preview.set({ key: plan.key, result });
      announce.set(
        `Previewed merge of ${plan.indices.length} turn(s) into ${revisionLabel(result.revision)}; nothing was written.`,
      );
    } catch (cause) {
      if (seq !== mergeSeq) return;
      mergeError.set(errorMessage(cause, "Could not preview the merge"));
    } finally {
      if (seq === mergeSeq) mergeBusy.set(false);
    }
  }

  async function applyMerge() {
    if (mergeBusy() || props.busy) return;
    const currentPreview = preview();
    const merge = currentMerge();
    if (
      !currentPreview
      || !merge
      || !merge.ok
      || !isMergePreviewCurrent(currentPreview, currentMergeKey())
    ) {
      mergeError.set(
        "Inputs changed since the preview. Run Preview merge again before applying; the draft was not changed.",
      );
      return;
    }
    const plan = merge;
    const previewResult = currentPreview.result;
    const seq = ++mergeSeq;
    mergeBusy.set(true);
    mergeError.set(null);
    mergeNotice.set(null);
    try {
      const result = await studioApi<StudioBranchMerge>({
        op: "branch_merge",
        base: plan.baseRevision,
        sources: [{ revision: plan.donorRevision, indices: plan.indices, at: plan.at }],
        preview: false,
        preview_revision: previewResult.revision,
      });
      if (seq !== mergeSeq) return;
      if (result.revision !== previewResult.revision) {
        mergeError.set(
          `The applied revision ${revisionLabel(result.revision)} did not match the previewed revision ${revisionLabel(previewResult.revision)}.`,
        );
      }
      preview.set(null);
      mergeResult.set(result);
      saveConfirm.set(null);
      saveError.set(null);
      saveMessage.set(null);
      mergeNotice.set(
        `Applied merge revision ${revisionLabel(result.revision)} (${result.item_count} item(s)). Your ${props.active} draft was not replaced until you choose an action below.`,
      );
      announce.set(`Applied merge producing revision ${revisionLabel(result.revision)}.`);
      void loadGraphState();
    } catch (cause) {
      if (seq !== mergeSeq) return;
      const message = errorMessage(cause, "Could not apply the merge");
      mergeError.set(message);
      if (/stale|conflict/i.test(message)) preview.set(null);
      announce.set("Merge apply was rejected; the draft was not changed.");
    } finally {
      if (seq === mergeSeq) mergeBusy.set(false);
    }
  }

  async function saveResultVersion(name: string, confirmedHead: string | null | undefined) {
    const result = mergeResult();
    if (!result || saveBusy()) return;
    const revision = result.revision;
    saveBusy.set(true);
    saveError.set(null);
    saveMessage.set(null);
    try {
      const fresh = await studioApi<StudioView[]>({ op: "views" });
      const existing = fresh.find((view) => view.name === name);
      if (confirmedHead === undefined && existing && existing.revision !== revision) {
        saveConfirm.set({ name, head: existing.revision });
        return;
      }
      if (confirmedHead !== undefined && existing?.revision !== confirmedHead) {
        throw new Error(
          `Saved view "${name}" changed from ${revisionLabel(confirmedHead)} while you were confirming; nothing was overwritten.`,
        );
      }
      const payload: {
        op: "show";
        revision: string;
        name: string;
        expected?: string;
      } = { op: "show", revision, name };
      if (existing?.revision) payload.expected = existing.revision;
      const saved = await studioApi<StudioItems>(payload);
      props.onRefreshViews();
      saveConfirm.set(null);
      saveMessage.set(
        `Saved view "${name}" at ${revisionLabel(saved.revision)}. The ${props.active} draft was not replaced.`,
      );
      announce.set(`Saved named version ${name}.`);
    } catch (cause) {
      saveConfirm.set(null);
      saveError.set(errorMessage(cause, "Could not save the named version"));
      props.onRefreshViews();
    } finally {
      saveBusy.set(false);
    }
  }

  function requestSaveResultVersion() {
    if (!mergeResult() || saveBusy()) return;
    const validated = validateVersionName(versionName());
    if (!validated.ok) {
      saveError.set(validated.error);
      return;
    }
    void saveResultVersion(validated.name, undefined);
  }

  function chooseWorkspaceTarget(selector: string | null) {
    workspaceTarget.set(selector);
    const next = selector ?? `revision:${props.draftRevision}`;
    announce.set(`Workspace checkpoint target: ${selectorLabel(next)}.`);
  }

  async function linkCheckpoint() {
    if (workspaceBusy() || props.busy) return;
    const checkpoint = checkpointInput().trim();
    if (!checkpoint) {
      workspaceError.set("Enter a workspace checkpoint id to link.");
      return;
    }
    const target = effectiveWorkspaceTarget();
    const scope = workspaceScope();
    workspaceBusy.set(true);
    workspaceError.set(null);
    workspaceNotice.set(null);
    try {
      const result = await studioApi<StudioBranchWorkspaceLinkResult>({
        op: "branch_workspace",
        action: "link",
        checkpoint,
        target,
      });
      checkpointInput.set("");
      workspaceNotice.set(
        `${result.created ? "Linked" : "Refreshed link for"} checkpoint ${result.checkpoint} to ${selectorLabel(target)}. No files were written or restored.`,
      );
      announce.set(`Linked workspace checkpoint ${result.checkpoint}.`);
      await loadWorkspaceState(scope === "target" ? "target" : "all", scope === "target" ? target : undefined);
    } catch (cause) {
      workspaceError.set(errorMessage(cause, "Could not link the workspace checkpoint"));
    } finally {
      workspaceBusy.set(false);
    }
  }

  async function unlinkCheckpoint(link: StudioBranchWorkspaceLink) {
    if (workspaceBusy() || props.busy) return;
    const selector = workspaceSelectorForLink(link);
    if (!selector) {
      workspaceError.set(
        "This checkpoint link has an unsupported target and cannot be unlinked here.",
      );
      return;
    }
    const target = effectiveWorkspaceTarget();
    const scope = workspaceScope();
    workspaceBusy.set(true);
    workspaceError.set(null);
    workspaceNotice.set(null);
    try {
      const result = await studioApi<StudioBranchWorkspaceUnlinkResult>({
        op: "branch_workspace",
        action: "unlink",
        checkpoint: link.checkpoint,
        target: selector,
      });
      workspaceNotice.set(
        `Unlinked checkpoint ${result.checkpoint} from ${selectorLabel(selector)} (${result.removed} association(s) removed). No files were written or restored.`,
      );
      announce.set(`Unlinked workspace checkpoint ${result.checkpoint}.`);
      await loadWorkspaceState(scope === "target" ? "target" : "all", scope === "target" ? target : undefined);
    } catch (cause) {
      workspaceError.set(errorMessage(cause, "Could not unlink the workspace checkpoint"));
    } finally {
      workspaceBusy.set(false);
    }
  }

  return (
    <View testID="studio-branch-board" accessibilityLabel="Branch management" class="min-w-0">
      <View class="flex-row flex-wrap items-center gap-2 border-b border-rule pb-3">
        <Icon name="GitFork" size={15} tone="muted" />
        <Text class="text-[15px] font-semibold text-ink">Branches</Text>
        <Text class="font-mono text-[11px] tabular-nums text-muted">
          {graph()
            ? `${graph()?.node_count ?? 0} node(s) · ${graph()?.edge_count ?? 0} edge(s)`
            : "lineage not loaded"}
        </Text>
        <Button
          size="sm"
          variant="ghost"
          class="ml-auto"
          disabled={graphBusy()}
          onPress={() => {
            void loadGraphState();
          }}
          accessibilityLabel="Refresh graph"
        >
          <Icon
            name={graphBusy() ? "LoaderCircle" : "RefreshCw"}
            size={13}
            tone="muted"
            class={graphBusy() ? "animate-spin" : undefined}
          />
          <Text class="text-[12px] font-medium">Refresh graph</Text>
        </Button>
      </View>
      <View
        role="status"
        accessibilityLiveRegion="polite"
        accessibilityLabel={announce()}
        testID="studio-branch-announce"
      />

      <View class="gap-5 pt-3">
        <View class="gap-3" accessibilityLabel="Branch lineage graph">
          <View class="flex-row flex-wrap items-center gap-2">
            <Icon name="ListTree" size={14} tone="muted" />
            <Text class="text-[14px] font-semibold text-ink">Lineage graph</Text>
            <If
              when={graphFocus()}
              else={<Text class="text-[11px] text-muted">All components</Text>}
            >
              {(focus) => (
                <Tip text={`Focused component: ${focus()}`}>
                  <Badge class="gap-1">
                    <Text class="text-[11px] leading-4 text-muted">
                      {`Focused: ${focus()}`}
                    </Text>
                  </Badge>
                </Tip>
              )}
            </If>
            <If when={graphFocus()}>
              <Button
                size="sm"
                variant="outline"
                class="ml-auto h-7"
                disabled={graphBusy()}
                onPress={() => {
                  void loadGraphState();
                }}
              >
                <Text class="text-xs font-medium">Show full graph</Text>
              </Button>
            </If>
          </View>

          <View class="gap-3">
            <If when={graphError()}>
              <View
                role="alert"
                class="flex-row flex-wrap items-center gap-2 border-l-2 border-danger bg-danger/5 px-2.5 py-1.5"
              >
                <Text class="min-w-0 flex-1 text-[11px] leading-5 text-danger">
                  {graphError()}
                </Text>
                <Button
                  size="sm"
                  variant="outline"
                  class="h-7"
                  disabled={graphBusy()}
                  onPress={() => {
                    void loadGraphState();
                  }}
                >
                  <Text class="text-xs font-medium">Retry</Text>
                </Button>
              </View>
            </If>
            <If when={!graph() && graphBusy()}>
              <View class="flex-row items-center gap-1.5">
                <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
                <Text class="text-[11px] text-muted">Loading lineage graph…</Text>
              </View>
            </If>
            <If when={graph() && (graph()?.nodes.length ?? 0) === 0}>
              <View class="border-t border-rule px-3 py-5">
                <Text class="text-center text-xs leading-5 text-muted">
                  No lineage nodes yet. Capture a session revision, save a named view, or create a local branch from the
                  workbench to start the branch graph.
                </Text>
              </View>
            </If>
            <If when={graph() && (graph()?.nodes.length ?? 0) > 0 && layout() !== null}>
              <If when={layout()}>
                {(currentLayout) => (
                  <View class="gap-3">
                    <If when={currentLayout().truncated}>
                      <WarnNote>
                        {`Large graph constrained: showing ${currentLayout().nodes.length} of ${currentLayout().totalNodes} node(s) and ${currentLayout().edges.length} of ${currentLayout().totalEdges} edge(s). Select a branch or revision node and choose "Focus component" to narrow the view.`}
                      </WarnNote>
                    </If>
                    <If
                      when={(graph()?.cycles.length ?? 0) > 0 || (graph()?.duplicates.length ?? 0) > 0}
                    >
                      <WarnNote>
                        {`Lineage guard: ${graph()?.cycles.length ?? 0} cycle(s), ${graph()?.duplicates.length ?? 0} duplicate edge(s). Cycles are reported and layout stops at cycle edges.`}
                      </WarnNote>
                    </If>
                    <If when={(graph()?.warnings.length ?? 0) > 0}>
                      <View class="gap-0.5">
                        <Each of={(graph()?.warnings ?? []).slice(0, 5)} key={(warning, index) => `${warning}-${index}`}>
                          {(warning) => (
                            <Text class="text-[11px] leading-5 text-muted">
                              {`Warning: ${warning()}`}
                            </Text>
                          )}
                        </Each>
                        <If when={(graph()?.warnings.length ?? 0) > 5}>
                          <Text class="text-[11px] leading-5 text-muted">
                            {`…and ${(graph()?.warnings.length ?? 0) - 5} more warning(s).`}
                          </Text>
                        </If>
                      </View>
                    </If>

                    <Scroll
                      ref={(element: ScrollRef) => {
                        graphListRef = element;
                      }}
                      focusable={true}
                      role="listbox"
                      accessibilityLabel="Lineage nodes. Arrow keys or j/k move, Home or End jump, Enter or Space selects."
                      captureKeys={GRAPH_CAPTURE_KEYS}
                      onKeyDown={handleGraphKeyDown}
                      onFocus={() => graphListFocused.set(true)}
                      onBlur={() => graphListFocused.set(false)}
                      onPress={() => {
                        graphListRef?.focus();
                      }}
                      class="max-h-72 shrink-0 border-t border-rule bg-card focus-visible:ring-2 focus-visible:ring-accent"
                      contentClass="grow"
                    >
                      <Each of={visibleNodes()} key={(node) => node.id}>
                        {(node, index) => (
                          <View
                            ref={(element: ViewRef) => {
                              nodeRefs.set(node().id, element);
                            }}
                            role="option"
                            accessibilityState={{ selected: selectedNodeId() === node().id }}
                            testID={`branch-node-${index()}`}
                            onPress={() => selectNode(node().id)}
                            class={cn(
                              "gap-0.5 border-b border-rule/60 px-2 py-1.5 last:border-b-0 active:opacity-80",
                              graphFocusIndex() === index() && "bg-surface ring-1 ring-accent",
                              selectedNodeId() === node().id && "bg-accent/10",
                            )}
                          >
                            <View class="flex-row flex-wrap items-center gap-1.5">
                              <Text class="font-mono text-[11px] text-muted">
                                {`${"  ".repeat(Math.min(currentLayout().depthById[node().id] ?? 0, 12))}${(currentLayout().depthById[node().id] ?? 0) > 0 ? "└─ " : ""}`}
                              </Text>
                              <Badge label={node().kind} />
                              <Text class="min-w-0 text-xs text-ink">
                                {branchNodeTitle(node())}
                              </Text>
                              <If when={node().local_only}>
                                <Badge label="local-only" />
                              </If>
                              <If when={node().available === false}>
                                <Badge label="not in archive" />
                              </If>
                              <If when={typeof node().item_count === "number"}>
                                <Text class="text-[11px] text-muted">{`${node().item_count} item(s)`}</Text>
                              </If>
                              <If when={(node().sources?.length ?? 0) > 0}>
                                <Text class="text-[11px] text-muted">{`${node().sources?.length ?? 0} source(s)`}</Text>
                              </If>
                              <If when={(node().views?.length ?? 0) > 0}>
                                <Text class="text-[11px] text-muted">
                                  {`view ${(node().views ?? []).join(", ")}`}
                                </Text>
                              </If>
                              <If when={(node().checkpoints?.length ?? 0) > 0}>
                                <Text class="text-[11px] text-muted">
                                  {`checkpoint ${(node().checkpoints ?? []).join(", ")}`}
                                </Text>
                              </If>
                              <If when={(node().workspace_checkpoints?.length ?? 0) > 0}>
                                <Text class="text-[11px] text-muted">
                                  {`${node().workspace_checkpoints?.length ?? 0} workspace link(s)`}
                                </Text>
                              </If>
                            </View>
                            <If
                              when={node().parents.length > 1}
                              else={
                                <If when={node().kind === "revision" && Boolean(node().revision)}>
                                  <Text class="truncate text-[11px] text-muted">
                                    {revisionLabel(node().revision)}
                                  </Text>
                                </If>
                              }
                            >
                              <Text class="truncate text-[11px] text-muted">
                                {`${node().parents.length} parents · multi-parent node`}
                              </Text>
                            </If>
                          </View>
                        )}
                      </Each>
                    </Scroll>

                    <Text class="text-[11px] leading-5 text-muted">
                      {"Keyboard: focus the list, Arrow keys or j/k move, Home/End jump, Enter or Space selects a node. "}
                      {currentLayout().truncated
                        ? `${currentLayout().hiddenNodes} node(s) and ${currentLayout().hiddenEdges} edge(s) hidden by the large-graph limit.`
                        : "All nodes are visible."}
                    </Text>

                    <SectionLabel>
                      {`Edges (${currentLayout().edges.length}${currentLayout().hiddenEdges > 0 ? ` of ${currentLayout().totalEdges}` : ""})`}
                    </SectionLabel>
                    <If
                      when={currentLayout().edges.length > 0}
                      else={<Text class="text-[11px] text-muted">No visible edges in this window.</Text>}
                    >
                      <Scroll class="max-h-36 shrink-0 border-t border-rule" contentClass="grow">
                        <Each
                          of={currentLayout().edges}
                          key={(edge, index) => `${edge.from}-${edge.to}-${edge.relation}-${index}`}
                        >
                          {(edge) => (
                            <Text class="border-b border-rule px-2 py-1.5 font-mono text-[11px] leading-5 text-muted last:border-b-0">
                              {branchEdgeSummary(edge(), labelForNodeId)}
                            </Text>
                          )}
                        </Each>
                      </Scroll>
                    </If>

                    <View class="gap-2 border-t border-rule pt-3">
                      <View class="flex-row flex-wrap items-center gap-1.5">
                        <Text class="text-xs font-semibold text-ink">Selected node</Text>
                        <If when={selectedNode()}>
                          {(node) => (
                            <Text class="min-w-0 font-mono text-[11px] text-muted">
                              {node().id}
                            </Text>
                          )}
                        </If>
                      </View>
                      <If
                        when={selectedNode()}
                        else={
                          <Text class="text-[11px] leading-5 text-muted">
                            Click a node or move with the keyboard and press Enter to inspect its sources and actions.
                          </Text>
                        }
                      >
                        {(node) => (
                          <View class="gap-2">
                            <Text class="text-xs font-medium text-ink">
                              {branchNodeTitle(node())}
                            </Text>
                            <View class="grid grid-cols-1 gap-1 sm:grid-cols-2">
                              <Text class="min-w-0 text-[11px] leading-5 text-muted">
                                {"Kind: "}
                                <Text class="text-ink">{node().kind}</Text>
                                {node().canonical_id ? ` · id ${node().canonical_id}` : ""}
                              </Text>
                              <Text class="min-w-0 text-[11px] leading-5 text-muted">
                                {"Revision: "}
                                <Text class="font-mono text-ink">
                                  {node().revision ?? node().snapshot_revision ?? "—"}
                                </Text>
                              </Text>
                              <If when={typeof node().item_count === "number"}>
                                <Text class="text-[11px] leading-5 text-muted">{`Items: ${node().item_count}`}</Text>
                              </If>
                              <If when={node().available !== undefined}>
                                <Text class="text-[11px] leading-5 text-muted">
                                  {node().available
                                    ? "Available in local archive"
                                    : "Not present in local archive"}
                                </Text>
                              </If>
                            </View>
                            <View class="gap-0.5">
                              <Text class="text-[11px] font-medium leading-5 text-ink">Sources</Text>
                              <If
                                when={(node().sources?.length ?? 0) > 0}
                                else={
                                  <Text class="text-[11px] leading-5 text-muted">
                                    {" — none recorded on this node."}
                                  </Text>
                                }
                              >
                                <View class="gap-0.5 border-l-2 border-rule pl-2">
                                  <Each
                                    of={node().sources ?? []}
                                    key={(sourceRef, index) => `${sourceRef.source}-${sourceRef.revision}-${index}`}
                                  >
                                    {(sourceRef) => (
                                      <Text class="font-mono text-[11px] leading-5 text-muted">
                                        {`${sourceRef().source} @ ${revisionLabel(sourceRef().revision)} · ${sourceRef().items} item(s)`}
                                      </Text>
                                    )}
                                  </Each>
                                </View>
                              </If>
                            </View>
                            <If when={(node().workspace_checkpoints?.length ?? 0) > 0}>
                              <View class="gap-0.5">
                                <Text class="text-[11px] font-medium leading-5 text-ink">
                                  Workspace checkpoint links
                                </Text>
                                <View class="gap-0.5 border-l-2 border-rule pl-2">
                                  <Each
                                    of={node().workspace_checkpoints ?? []}
                                    key={(ref, index) => `${ref.checkpoint}-${ref.source}-${index}`}
                                  >
                                    {(ref) => (
                                      <Text class="font-mono text-[11px] leading-5 text-muted">
                                        {`${ref().checkpoint}${ref().label ? ` · ${ref().label}` : ""} · ${ref().source} · target ${ref().target_kind}:${ref().target_id}${ref().revision ? ` @ ${revisionLabel(ref().revision)}` : ""}`}
                                      </Text>
                                    )}
                                  </Each>
                                </View>
                              </View>
                            </If>
                            <View class="grid grid-cols-1 gap-1 sm:grid-cols-2">
                              <Text class="min-w-0 text-[11px] leading-5 text-muted">
                                {`Parents: ${
                                  node().parents.length === 0
                                    ? "none (root)"
                                    : node().parents.slice(0, MAX_LISTED_REFS).map(labelForNodeId).join(" · ")
                                }${node().parents.length > MAX_LISTED_REFS ? ` · +${node().parents.length - MAX_LISTED_REFS} more` : ""}`}
                              </Text>
                              <Text class="min-w-0 text-[11px] leading-5 text-muted">
                                {`Children: ${
                                  node().children.length === 0
                                    ? "none"
                                    : node().children.slice(0, MAX_LISTED_REFS).map(labelForNodeId).join(" · ")
                                }${node().children.length > MAX_LISTED_REFS ? ` · +${node().children.length - MAX_LISTED_REFS} more` : ""}`}
                              </Text>
                            </View>
                            <View class="flex-row flex-wrap items-center gap-1">
                              <Tip
                                text={
                                  selectedSelector()
                                    ? "Use this node as the left side of Compare"
                                    : "Only branch and revision nodes can be compared"
                                }
                              >
                                <Button
                                  size="sm"
                                  variant="outline"
                                  disabled={!selectedSelector()}
                                  onPress={() => {
                                    const selector = selectedSelector();
                                    if (selector) setCompareSide("left", selector);
                                  }}
                                >
                                  <Text class="text-xs font-medium">Set as left</Text>
                                </Button>
                              </Tip>
                              <Tip
                                text={
                                  selectedSelector()
                                    ? "Use this node as the right side of Compare"
                                    : "Only branch and revision nodes can be compared"
                                }
                              >
                                <Button
                                  size="sm"
                                  variant="outline"
                                  disabled={!selectedSelector()}
                                  onPress={() => {
                                    const selector = selectedSelector();
                                    if (selector) setCompareSide("right", selector);
                                  }}
                                >
                                  <Text class="text-xs font-medium">Set as right</Text>
                                </Button>
                              </Tip>
                              <Tip
                                text={
                                  selectedFocus()
                                    ? "Reload the graph for the connected component containing this node"
                                    : "Only branch and revision nodes can narrow the graph"
                                }
                              >
                                <Button
                                  size="sm"
                                  variant="outline"
                                  disabled={!selectedFocus() || graphBusy()}
                                  onPress={() => {
                                    const focus = selectedFocus();
                                    if (focus) {
                                      void loadGraphState(focus, branchNodeTitle(selectedNode() ?? node()));
                                    }
                                  }}
                                >
                                  <Icon name="Focus" size={14} tone="ink" />
                                  <Text class="text-xs font-medium">Focus component</Text>
                                </Button>
                              </Tip>
                              <Tip
                                text={
                                  node().revision
                                    ? "Load this node's revision as the merge donor"
                                    : "This node has no revision to merge from"
                                }
                              >
                                <Button
                                  size="sm"
                                  variant="outline"
                                  disabled={!node().revision || donorBusy()}
                                  onPress={() => {
                                    void loadDonor(node().id);
                                  }}
                                >
                                  <Icon name="GitMerge" size={14} tone="ink" />
                                  <Text class="text-xs font-medium">Use as merge donor</Text>
                                </Button>
                              </Tip>
                              <Tip
                                text={
                                  selectedSelector()
                                    ? "Show workspace checkpoint links for this node"
                                    : "Only branch and revision nodes can be checkpoint targets"
                                }
                              >
                                <Button
                                  size="sm"
                                  variant="outline"
                                  disabled={!selectedSelector() || workspaceBusy()}
                                  onPress={() => {
                                    const selector = selectedSelector();
                                    if (!selector) return;
                                    chooseWorkspaceTarget(selector);
                                    void loadWorkspaceState("target", selector);
                                    workspacePanelNode?.reveal({ vertical: "nearest" });
                                  }}
                                >
                                  <Icon name="FolderGit2" size={14} tone="ink" />
                                  <Text class="text-xs font-medium">Checkpoints here</Text>
                                </Button>
                              </Tip>
                            </View>
                          </View>
                        )}
                      </If>
                    </View>
                  </View>
                )}
              </If>
            </If>
          </View>
        </View>

        <View class="grid grid-cols-1 gap-4 border-t border-rule pt-4 xl:grid-cols-2">
          {/* Compare */}
          <View class="min-w-0 gap-3" accessibilityLabel="Compare branches">
            <View class="flex-row flex-wrap items-center gap-2">
              <Icon name="GitCompare" size={14} tone="muted" />
              <Text class="text-[14px] font-semibold text-ink">Compare branches</Text>
              <Button
                size="sm"
                variant="outline"
                class="ml-auto h-7"
                disabled={compareBusy() || !compareLeft() || !compareRight()}
                onPress={() => {
                  void runCompare();
                }}
              >
                <Icon
                  name={compareBusy() ? "LoaderCircle" : "Play"}
                  size={14}
                  tone="ink"
                  class={compareBusy() ? "animate-spin" : undefined}
                />
                <Text class="text-xs font-medium">Compare</Text>
              </Button>
            </View>
            <View class="gap-3">
              <View class="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
                <Each of={["left", "right"] as const} key={(side) => side}>
                  {(side) => {
                    const selector = () => (side() === "left" ? compareLeft() : compareRight());
                    return (
                      <View class="min-w-0 gap-1 rounded-sm bg-surface px-2.5 py-2">
                        <View class="flex-row items-center gap-1">
                          <SectionLabel>{side()}</SectionLabel>
                          <IconButton
                            icon="X"
                            label={`Clear ${side()} compare selection`}
                            variant="ghost"
                            iconSize={12}
                            class="ml-auto h-6 w-6"
                            disabled={!selector()}
                            onPress={() => {
                              if (side() === "left") compareLeft.set(null);
                              else compareRight.set(null);
                              compareError.set(null);
                            }}
                          />
                        </View>
                        <If
                          when={selector()}
                          else={
                            <Text class="text-[11px] leading-5 text-muted">
                              {`Select a branch or revision node and use Set as ${side()}.`}
                            </Text>
                          }
                        >
                          {(current) => (
                            <View class="gap-0.5">
                              <Text class="text-[11px] leading-5 text-ink">
                                {selectorLabel(current())}
                              </Text>
                              <Text class="font-mono text-[11px] leading-5 text-muted">
                                {current()}
                              </Text>
                            </View>
                          )}
                        </If>
                      </View>
                    );
                  }}
                </Each>
              </View>
              <View class="flex-row flex-wrap items-center gap-1">
                <Button
                  size="sm"
                  variant="outline"
                  disabled={!compareLeft() || !compareRight()}
                  onPress={swapCompareSides}
                >
                  <Text class="text-xs font-medium">Swap sides</Text>
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={!compareLeft() && !compareRight() && !compareResult()}
                  onPress={clearCompare}
                >
                  <Text class="text-xs font-medium">Clear comparison</Text>
                </Button>
              </View>
              <If when={compareError()}>
                <ErrorNote message={compareError() ?? ""} />
              </If>
              <If when={compareBusy()}>
                <View class="flex-row items-center gap-1.5">
                  <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
                  <Text class="text-[11px] text-muted">Comparing…</Text>
                </View>
              </If>
              <If when={!compareResult() && !compareBusy() && !compareError()}>
                <Text class="text-[11px] leading-5 text-muted">
                  Pick two branch or revision nodes from the graph. Only immutable revision and branch selectors are
                  sent; no view or checkpoint alias can shift underneath the comparison.
                </Text>
              </If>
              <If when={compare()}>
                {(current) => (
                  <View class="gap-2">
                    <If when={compareStale()}>
                      <WarnNote>
                        The left or right selection changed after this comparison. Run Compare again to refresh it.
                      </WarnNote>
                    </If>
                    <View class="flex-row flex-wrap items-center gap-1.5">
                      <Badge class="border-ink bg-ink">
                        <Text class="text-[11px] leading-4 text-paper">
                          {current().relationship}
                        </Text>
                      </Badge>
                      <Text class="text-[11px] leading-5 text-ink">
                        {relationshipLabel(current().relationship)}
                      </Text>
                    </View>
                    <Text class="text-[11px] leading-5 text-muted">{forkPointLabel()}</Text>
                    <View class="grid grid-cols-1 gap-1 sm:grid-cols-2">
                      <View class="min-w-0 gap-0.5">
                        <Text class="text-[11px] font-medium leading-5 text-ink">
                          {`Fork points (${forkPoints().length})`}
                        </Text>
                        <If
                          when={forkPoints().length > 0}
                          else={<Text class="text-[11px] leading-5 text-muted">None.</Text>}
                        >
                          <View class="gap-0.5">
                            <Each of={forkPoints().slice(0, MAX_LISTED_REFS)} key={(point, index) => `${point}-${index}`}>
                              {(point) => (
                                <Text class="font-mono text-[11px] leading-5 text-muted">
                                  {selectorLabel(point())}
                                </Text>
                              )}
                            </Each>
                            <If when={forkPoints().length > MAX_LISTED_REFS}>
                              <Text class="text-[11px] leading-5 text-muted">
                                {`…and ${forkPoints().length - MAX_LISTED_REFS} more`}
                              </Text>
                            </If>
                          </View>
                        </If>
                      </View>
                      <View class="min-w-0 gap-0.5">
                        <Text class="text-[11px] font-medium leading-5 text-ink">
                          {`Common ancestors (${current().common_ancestors.length})`}
                        </Text>
                        <If
                          when={current().common_ancestors.length > 0}
                          else={<Text class="text-[11px] leading-5 text-muted">None.</Text>}
                        >
                          <View class="gap-0.5">
                            <Each
                              of={current().common_ancestors.slice(0, MAX_LISTED_REFS)}
                              key={(ancestor, index) => `${ancestor}-${index}`}
                            >
                              {(ancestor) => (
                                <Text class="font-mono text-[11px] leading-5 text-muted">
                                  {selectorLabel(ancestor())}
                                </Text>
                              )}
                            </Each>
                            <If when={current().common_ancestors.length > MAX_LISTED_REFS}>
                              <Text class="text-[11px] leading-5 text-muted">
                                {`…and ${current().common_ancestors.length - MAX_LISTED_REFS} more`}
                              </Text>
                            </If>
                          </View>
                        </If>
                      </View>
                    </View>
                    <View class="gap-1">
                      <Text class="text-[11px] font-medium leading-5 text-ink">
                        {`Sources ${current().source_changed ? "· source snapshot changed" : "· snapshots match on shared sources"}`}
                      </Text>
                      <If
                        when={current().common_sources.length > 0}
                        else={
                          <Text class="text-[11px] leading-5 text-muted">
                            The two sides share no source snapshots.
                          </Text>
                        }
                      >
                        <View class="gap-1">
                          <Each
                            of={current().common_sources.slice(0, MAX_LISTED_REFS)}
                            key={(entry, index) => `${entry.source}-${index}`}
                          >
                            {(entry) => (
                              <View class="gap-0.5 rounded-sm bg-surface px-2.5 py-2">
                                <View class="flex-row flex-wrap items-center gap-1.5">
                                  <Text class="font-mono text-[11px] leading-5 text-ink">
                                    {entry().source}
                                  </Text>
                                  <Badge
                                    variant={entry().snapshots_match ? "default" : "warning"}
                                    label={entry().snapshots_match ? "match" : "changed"}
                                  />
                                </View>
                                <Text class="font-mono text-[11px] leading-5 text-muted">
                                  {`left ${entry().left_snapshots.map(revisionLabel).join(", ") || "—"}`}
                                </Text>
                                <Text class="font-mono text-[11px] leading-5 text-muted">
                                  {`right ${entry().right_snapshots.map(revisionLabel).join(", ") || "—"}`}
                                </Text>
                              </View>
                            )}
                          </Each>
                          <If when={current().common_sources.length > MAX_LISTED_REFS}>
                            <Text class="text-[11px] leading-5 text-muted">
                              {`…and ${current().common_sources.length - MAX_LISTED_REFS} more shared source(s).`}
                            </Text>
                          </If>
                        </View>
                      </If>
                      <If when={changedSources().length > 0}>
                        <Text class="text-[11px] leading-5 text-warn">
                          {`${changedSources().length} shared source snapshot(s) differ between the two sides.`}
                        </Text>
                      </If>
                    </View>
                    <If when={current().cycles.length > 0 || current().duplicates.length > 0}>
                      <Text class="text-[11px] leading-5 text-warn">
                        {`Lineage guard: ${current().cycles.length} cycle(s), ${current().duplicates.length} duplicate edge(s).`}
                      </Text>
                    </If>
                    <View class="gap-1">
                      <Text class="text-xs font-medium text-ink">Differences</Text>
                      <If
                        when={current().diff}
                        else={
                          <Text class="text-[11px] leading-5 text-muted">
                            No revision-level diff is available for these nodes.
                          </Text>
                        }
                      >
                        {(diff) => (
                          <View class="gap-1">
                            <Text class="font-mono text-[11px] leading-5 text-muted">
                              {`diff ${diffSummary(diff())}`}
                            </Text>
                            <StudioDiffView
                              left={diff().left}
                              right={diff().right}
                              changes={diff().changes}
                              stale={compareStale()}
                            />
                          </View>
                        )}
                      </If>
                    </View>
                  </View>
                )}
              </If>
            </View>
          </View>

          {/* Merge */}
          <View class="min-w-0 gap-3 xl:border-l xl:border-rule xl:pl-4" accessibilityLabel="Selective merge">
            <View class="flex-row flex-wrap items-center gap-2">
              <Icon name="GitMerge" size={14} tone="muted" />
              <Text class="text-[14px] font-semibold text-ink">Selective merge</Text>
              <Text class="ml-auto font-mono text-[11px] tabular-nums text-muted">
                {`base ${revisionLabel(props.draftRevision)} · ${props.draftItems.length} item(s)`}
              </Text>
            </View>
            <View class="gap-3">
              <Text class="text-[11px] leading-5 text-muted">
                {`Base is the active ${props.active} draft revision ${revisionLabel(props.draftRevision)} (immutable). Choose a donor branch or revision, select exact donor turns and an insertion position, preview, then apply explicitly.`}
              </Text>

              <View class="flex-row flex-wrap items-end gap-2">
                <View class="min-w-0 flex-1 shrink gap-1">
                  <Text class="text-[11px] leading-5 text-muted">Donor branch or revision</Text>
                  <Select
                    accessibilityLabel="Merge donor branch or revision"
                    class="w-full"
                    value={donorNodeId() ?? ""}
                    options={donorSelectOptions()}
                    onChange={(value) => {
                      void loadDonor(value || null);
                    }}
                    disabled={donorBusy() || mergeBusy()}
                  />
                </View>
                <If when={donorRevision()}>
                  <Button
                    size="sm"
                    variant="ghost"
                    class="h-7"
                    disabled={donorBusy() || mergeBusy()}
                    onPress={() => {
                      void loadDonor(null);
                    }}
                  >
                    <Text class="text-xs font-medium">Clear donor</Text>
                  </Button>
                </If>
              </View>

              <If when={donorOptions().length === 0 && !donorNodeId()}>
                <Text class="text-[11px] leading-5 text-muted">
                  No branch or revision nodes with an immutable revision are available yet.
                </Text>
              </If>
              <If when={donorError()}>
                <ErrorNote message={donorError() ?? ""} />
              </If>
              <If when={donorBusy()}>
                <View class="flex-row items-center gap-1.5">
                  <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
                  <Text class="text-[11px] text-muted">Loading donor turns…</Text>
                </View>
              </If>

              <If when={Boolean(donorRevision()) && !donorBusy() && !donorError()}>
                <View class="gap-2">
                  <View class="flex-row flex-wrap items-center gap-1">
                    <Text class="text-xs font-medium text-ink">
                      {`Donor turns · ${revisionLabel(donorRevision())}`}
                    </Text>
                    <Text class="font-mono text-[11px] text-muted">
                      {`${mergeSelected().length} of ${donorItems().length} selected`}
                    </Text>
                    <Button
                      size="sm"
                      variant="outline"
                      class="ml-auto"
                      disabled={donorItems().length === 0 || mergeBusy()}
                      onPress={() => mergeSelected.set(allPositions(donorItems().length))}
                    >
                      <Text class="text-xs font-medium">All</Text>
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={mergeSelected().length === 0 || mergeBusy()}
                      onPress={() => mergeSelected.set([])}
                    >
                      <Text class="text-xs font-medium">None</Text>
                    </Button>
                  </View>
                  <StudioItemList
                    items={donorItems()}
                    selected={mergeSelected()}
                    focus={mergeFocus()}
                    busy={mergeBusy() || donorBusy()}
                    label={`Donor turns in revision ${revisionLabel(donorRevision())}`}
                    emptyMessage="This donor revision has no turns to merge."
                    class="max-h-56 border-t border-rule"
                    onStateChange={(state) => {
                      mergeSelected.set(normalizeSelection(state.selected, donorItems().length));
                      mergeFocus.set(state.focus);
                    }}
                    onAnnounce={(message) => announce.set(message)}
                  />
                  <View class="gap-1">
                    <Text class="text-[11px] leading-5 text-muted">
                      {`Insertion position (1..${props.draftItems.length + 1})`}
                    </Text>
                    <TextInput
                      value={insertAt()}
                      onChange={(value) => insertAt.set(value)}
                      accessibilityLabel="Merge insertion position"
                      disabled={mergeBusy()}
                      maxLength={7}
                      class="h-8 w-28 font-mono"
                    />
                  </View>
                  <Text class="text-[11px] leading-5 text-muted">
                    {describeInsertPosition(insertNumber(), props.draftItems.length)}
                  </Text>
                </View>
              </If>

              <If when={Boolean(mergeSelectionError()) && Boolean(donorRevision()) && !donorBusy()}>
                <Text class="text-[11px] leading-5 text-muted" role="status">
                  {mergeSelectionError() ?? ""}
                </Text>
              </If>

              <View class="flex-row flex-wrap items-center gap-1">
                <Tip text="Compute the merged revision and diff without writing anything">
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={
                      mergeBusy()
                      || props.busy
                      || donorBusy()
                      || !donorRevision()
                      || donorItems().length === 0
                      || !currentMerge()?.ok
                    }
                    onPress={() => {
                      void previewMerge();
                    }}
                  >
                    <Icon
                      name={mergeBusy() ? "LoaderCircle" : "Eye"}
                      size={14}
                      tone="ink"
                      class={mergeBusy() ? "animate-spin" : undefined}
                    />
                    <Text class="text-xs font-medium">Preview merge</Text>
                  </Button>
                </Tip>
                <Tip
                  text={
                    preview() && isMergePreviewCurrent(preview(), currentMergeKey())
                      ? "Write the previewed immutable revision"
                      : "Preview the current inputs before applying"
                  }
                >
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={
                      mergeBusy()
                      || props.busy
                      || donorBusy()
                      || !preview()
                      || !isMergePreviewCurrent(preview(), currentMergeKey())
                    }
                    onPress={() => {
                      void applyMerge();
                    }}
                  >
                    <Icon name="Check" size={14} tone="accent-ink" />
                    <Text class="text-xs font-medium">Apply merge</Text>
                  </Button>
                </Tip>
              </View>

              <If when={mergeError()}>
                <ErrorNote message={mergeError() ?? ""} />
              </If>
              <If when={mergeNotice()}>
                <NoticeNote message={mergeNotice() ?? ""} />
              </If>

              <If when={preview()}>
                {(current) => (
                  <View class="gap-2 border-t border-rule pt-3">
                    <View class="flex-row flex-wrap items-center gap-1.5">
                      <Badge class="border-ink">
                        <Text class="text-[11px] leading-4 text-ink">Preview only</Text>
                      </Badge>
                      <Text class="text-[11px] leading-5 text-muted">nothing written</Text>
                      <Text class="ml-auto font-mono text-[11px] tabular-nums text-ink">
                        {revisionLabel(current().result.revision)}
                      </Text>
                    </View>
                    <If when={previewStale()}>
                      <WarnNote>
                        Inputs changed since this preview, or the current selection is invalid. Run Preview merge again
                        before applying; the draft was not changed.
                      </WarnNote>
                    </If>
                    <Text class="text-[11px] leading-5 text-muted">
                      {`${current().result.item_count} item(s) · ${
                        current().result.would_create_revision === false
                          ? "existing revision reused"
                          : "new immutable revision"
                      } · ${current().result.sources
                        .map((entry) => `turns ${entry.indices.join(",")} at ${entry.at} from ${revisionLabel(entry.revision)}`)
                        .join("; ")}`}
                    </Text>
                    <Text class="text-[11px] leading-5 text-muted">
                      {`Parents: ${current().result.lineage.parents.map((parent) => `${parent.kind}:${parent.id}`).join(" · ") || "none"}`}
                    </Text>
                    <Text class="font-mono text-[11px] leading-5 text-muted">
                      {`diff ${diffSummary(current().result.diff)}`}
                    </Text>
                    <StudioDiffView
                      left={current().result.diff.left}
                      right={current().result.diff.right}
                      changes={current().result.diff.changes}
                      stale={previewStale()}
                    />
                  </View>
                )}
              </If>

              <If when={mergeResult()}>
                {(result) => (
                  <View class="gap-2 border-t border-rule pt-3">
                    <View class="flex-row flex-wrap items-center gap-1.5">
                      <Badge variant="verified" label="Applied" />
                      <Text class="min-w-0 font-mono text-[11px] text-ink">
                        {revisionLabel(result().revision)}
                      </Text>
                      <Text class="text-[11px] leading-5 text-muted">
                        {`${result().created ? "new revision" : "existing revision reused"} · ${result().item_count} item(s)`}
                      </Text>
                    </View>
                    <Text class="text-[11px] leading-5 text-muted">
                      {`Base ${revisionLabel(result().base.revision)}${
                        result().base.revision !== props.draftRevision
                          ? ` (applied against an earlier draft revision; current draft is ${revisionLabel(props.draftRevision)})`
                          : ""
                      } · Parents: ${result().lineage.parents.map((parent) => `${parent.kind}:${parent.id}`).join(" · ") || "none"}`}
                    </Text>
                    <StudioDiffView
                      left={result().diff.left}
                      right={result().diff.right}
                      changes={result().diff.changes}
                    />
                    <View class="flex-row flex-wrap items-center gap-1.5 border-t border-rule pt-2">
                      <Tip text="Replace the active draft with this merged revision; no saved view moves">
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={props.busy || mergeBusy()}
                          onPress={() => {
                            props.onOpenRevisionResult(result().revision, result().items);
                            mergeNotice.set(
                              `Opened revision ${revisionLabel(result().revision)} in the ${props.active} draft as an unsaved working revision.`,
                            );
                          }}
                        >
                          <Icon name="Eye" size={14} tone="ink" />
                          <Text class="text-xs font-medium">Open result</Text>
                        </Button>
                      </Tip>
                      <Tip text="Create a local archive branch from this revision using the workbench confirmation">
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={props.busy || mergeBusy()}
                          onPress={() =>
                            props.onRequestForkRevision(result().revision, result().items.length)
                          }
                        >
                          <Icon name="GitFork" size={14} tone="ink" />
                          <Text class="text-xs font-medium">Create local branch</Text>
                        </Button>
                      </Tip>
                    </View>

                    <View class="gap-1.5 border-t border-rule pt-3">
                      <Text class="text-xs font-medium text-ink">Save result as a named version</Text>
                      <View class="flex-row flex-wrap items-end gap-2">
                        <TextInput
                          value={versionName()}
                          onChange={(value) => versionName.set(value)}
                          onSubmit={() => requestSaveResultVersion()}
                          placeholder={props.draftName || "Version name"}
                          accessibilityLabel="Named version for merged result"
                          maxLength={256}
                          disabled={saveBusy()}
                          class="min-w-0 flex-1"
                        />
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={saveBusy() || !versionName().trim() || props.busy}
                          onPress={requestSaveResultVersion}
                        >
                          <Icon
                            name={saveBusy() ? "LoaderCircle" : "Save"}
                            size={14}
                            tone="ink"
                            class={saveBusy() ? "animate-spin" : undefined}
                          />
                          <Text class="text-xs font-medium">Save version</Text>
                        </Button>
                      </View>
                      <Text class="text-[11px] leading-5 text-muted">
                        Checks the current saved head first and uses compare-and-swap; a conflict keeps the draft and
                        this result intact.
                      </Text>
                      <If when={saveConfirm()}>
                        {(confirm) => (
                          <View
                            role="alertdialog"
                            accessibilityLabel="Confirm replacing saved view head"
                            class="gap-2 border-l-2 border-warn bg-warn/5 px-2.5 py-2"
                          >
                            <Text class="text-[11px] leading-5 text-warn">
                              {`Saved view "${confirm().name}" is at ${revisionLabel(confirm().head)}. Saving this result moves that named head to ${revisionLabel(result().revision)}. The previous revision stays addressable in history; the draft is unchanged.`}
                            </Text>
                            <View class="flex-row flex-wrap items-center gap-1">
                              <Button
                                size="sm"
                                variant="primary"
                                disabled={saveBusy()}
                                onPress={() => {
                                  void saveResultVersion(confirm().name, confirm().head);
                                }}
                              >
                                <Text class="text-xs font-medium">Replace saved head</Text>
                              </Button>
                              <Button
                                size="sm"
                                variant="outline"
                                disabled={saveBusy()}
                                onPress={() => saveConfirm.set(null)}
                              >
                                <Text class="text-xs font-medium">Cancel</Text>
                              </Button>
                            </View>
                          </View>
                        )}
                      </If>
                      <If when={saveError()}>
                        <Text class="text-[11px] leading-5 text-danger" role="alert">
                          {saveError()}
                        </Text>
                      </If>
                      <If when={saveMessage()}>
                        <Text class="text-[11px] leading-5 text-verified" role="status">
                          {saveMessage()}
                        </Text>
                      </If>
                    </View>
                  </View>
                )}
              </If>
            </View>
          </View>
        </View>

        {/* Workspace checkpoints */}
        <View
          ref={(element: ViewRef) => {
            workspacePanelNode = element;
          }}
          class="gap-3 border-t border-rule pt-4"
          accessibilityLabel="Workspace checkpoint links"
          testID="studio-workspace-panel"
        >
          <View class="flex-row flex-wrap items-center gap-2">
            <Icon name="FolderGit2" size={14} tone="muted" />
            <Text class="text-[14px] font-semibold text-ink">Workspace checkpoints</Text>
            <Text class="font-mono text-[11px] tabular-nums text-muted">
              {`${workspaceLinks() === null ? "not loaded" : `${workspaceCount()} link(s)`} · ${workspaceScope() === "all" ? "all links" : "filtered by target"}`}
            </Text>
            <View class="ml-auto flex-row flex-wrap items-center gap-1">
              <Button
                size="sm"
                variant="outline"
                class="h-7"
                disabled={workspaceBusy()}
                onPress={() => {
                  void loadWorkspaceState("all");
                }}
              >
                <Icon
                  name={workspaceBusy() ? "LoaderCircle" : "RefreshCw"}
                  size={14}
                  tone="ink"
                  class={workspaceBusy() ? "animate-spin" : undefined}
                />
                <Text class="text-xs font-medium">List all</Text>
              </Button>
              <Button
                size="sm"
                variant="outline"
                class="h-7"
                disabled={workspaceBusy()}
                onPress={() => {
                  void loadWorkspaceState("target");
                }}
              >
                <Text class="text-xs font-medium">List for target</Text>
              </Button>
            </View>
          </View>
          <View class="gap-3">
            <Text class="text-[11px] leading-5 text-muted">
              Link, view, and unlink existing workspace checkpoints only. Workspace restore is disabled and no files or
              repositories are written. Repository paths are never sent to the browser.
            </Text>
            <View class="flex-row flex-wrap items-center gap-2 rounded-sm bg-surface px-3 py-2">
              <Text class="text-[11px] leading-5 text-muted">Target</Text>
              <Text class="text-[11px] leading-5 text-ink">
                {selectorLabel(effectiveWorkspaceTarget())}
              </Text>
              <Text class="font-mono text-[11px] leading-5 text-muted">
                {effectiveWorkspaceTarget()}
              </Text>
              <If
                when={workspaceTarget()}
                else={
                  <Text class="ml-auto text-[11px] leading-5 text-muted">
                    {`active ${props.active} draft`}
                  </Text>
                }
              >
                <Button
                  size="sm"
                  variant="ghost"
                  class="ml-auto h-7"
                  disabled={workspaceBusy()}
                  onPress={() => {
                    chooseWorkspaceTarget(null);
                    void loadWorkspaceState("target", `revision:${props.draftRevision}`);
                  }}
                >
                  <Text class="text-xs font-medium">Use active draft revision</Text>
                </Button>
              </If>
            </View>

            <View class="flex-row flex-wrap items-end gap-2">
              <View class="min-w-0 flex-1 shrink gap-1">
                <Text class="text-[11px] leading-5 text-muted">Workspace checkpoint id</Text>
                <TextInput
                  value={checkpointInput()}
                  onChange={(value) => checkpointInput.set(value)}
                  onSubmit={() => {
                    void linkCheckpoint();
                  }}
                  placeholder="Paste an existing workspace checkpoint id"
                  accessibilityLabel="Workspace checkpoint id"
                  maxLength={256}
                  disabled={workspaceBusy()}
                  class="font-mono text-[11px]"
                />
              </View>
              <Tip text="Link an existing workspace checkpoint to the target above">
                <Button
                  size="sm"
                  variant="outline"
                  disabled={workspaceBusy() || props.busy || !checkpointInput().trim()}
                  onPress={() => {
                    void linkCheckpoint();
                  }}
                >
                  <Icon name="Link2" size={14} tone="ink" />
                  <Text class="text-xs font-medium">Link checkpoint</Text>
                </Button>
              </Tip>
            </View>

            <If when={workspaceError()}>
              <ErrorNote message={workspaceError() ?? ""} />
            </If>
            <If when={workspaceNotice()}>
              <NoticeNote message={workspaceNotice() ?? ""} />
            </If>

            <If
              when={workspaceLinks() !== null}
              else={
                <Text class="text-[11px] leading-5 text-muted">
                  {workspaceBusy()
                    ? "Loading workspace checkpoint links…"
                    : "Choose List all or List for target to view links."}
                </Text>
              }
            >
              <If
                when={(workspaceLinks()?.length ?? 0) > 0}
                else={
                  <View class="border-t border-rule px-3 py-5">
                    <Text class="text-center text-xs leading-5 text-muted">
                      No workspace checkpoint links were returned for this view. Link an existing checkpoint above or
                      switch to List all; restore remains unavailable here.
                    </Text>
                  </View>
                }
              >
                <View class="border-t border-rule">
                  <Each
                    of={workspaceLinks() ?? []}
                    key={(link, index) => `${link.checkpoint}-${link.target.kind}-${link.target.id}-${index}`}
                  >
                    {(link) => (
                      <View class="gap-1 border-b border-rule py-2.5 last:border-b-0">
                        <View class="flex-row flex-wrap items-center gap-1.5">
                          <Text class="min-w-0 font-mono text-[11px] text-ink">
                            {link().checkpoint}
                          </Text>
                          <If when={link().label}>
                            <Text class="text-xs text-ink">{link().label}</Text>
                          </If>
                          <Badge label={link().source} />
                          <Tip
                            text={
                              workspaceSelectorForLink(link())
                                ? "Remove this checkpoint association; no files are touched"
                                : "Unsupported link target"
                            }
                          >
                            <Button
                              size="sm"
                              variant="outline"
                              class="ml-auto"
                              disabled={
                                workspaceBusy() || props.busy || !workspaceSelectorForLink(link())
                              }
                              onPress={() => {
                                void unlinkCheckpoint(link());
                              }}
                            >
                              <Icon name="Unlink" size={14} tone="ink" />
                              <Text class="text-xs font-medium">Unlink</Text>
                            </Button>
                          </Tip>
                        </View>
                        <Text class="font-mono text-[11px] leading-5 text-muted">
                          {`target ${link().target.kind}:${link().target.id} · revision ${revisionLabel(link().revision)}${link().branch ? ` · git ${link().branch}` : ""}${link().head ? ` · head ${(link().head ?? "").slice(0, 12)}` : ""}${link().created_at ? ` · ${link().created_at}` : ""}`}
                        </Text>
                      </View>
                    )}
                  </Each>
                </View>
              </If>
            </If>
            <If when={workspaceBusy()}>
              <View class="flex-row items-center gap-1.5">
                <Icon name="LoaderCircle" size={12} tone="muted" class="animate-spin" />
                <Text class="text-[11px] text-muted">Updating workspace checkpoint links…</Text>
              </View>
            </If>
            <View class="flex-row items-start gap-1">
              <Icon name="Info" size={12} tone="muted" class="mt-1" />
              <Text class="min-w-0 flex-1 text-[11px] leading-5 text-muted">
                Associations are local metadata between a Studio version or branch and an existing workspace checkpoint.
                The desktop console never restores or writes workspace files.
              </Text>
            </View>
          </View>
        </View>
      </View>
    </View>
  );
}
