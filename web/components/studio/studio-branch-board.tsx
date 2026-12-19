"use client";

import { useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import {
  Check,
  Eye,
  FolderGit2,
  Focus,
  GitCompare,
  GitFork,
  GitMerge,
  Info,
  Link2,
  ListTree,
  Loader2,
  Play,
  RefreshCw,
  Save,
  Unlink,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  revisionLabel,
  studioApi,
  type StudioDestination,
  type StudioItem,
  type StudioItems,
  type StudioView,
} from "@/lib/studio";
import {
  allPositions,
  normalizeSelection,
} from "@/lib/studio-editor";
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
  type StudioBranchNode,
  type StudioBranchWorkspaceLink,
  type StudioBranchWorkspaceLinkResult,
  type StudioBranchWorkspaceList,
  type StudioBranchWorkspaceRequest,
  type StudioBranchWorkspaceUnlinkResult,
} from "@/lib/studio-branch";
import { StudioDiffView } from "@/components/studio/studio-diff-view";
import { StudioItemList } from "@/components/studio/studio-item-list";
import { cn } from "@/lib/utils";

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

function errorMessage(cause: unknown, fallback: string) {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}

const MAX_LISTED_REFS = 20;

export function StudioBranchBoard({
  source,
  active,
  draftName,
  draftRevision,
  draftItems,
  busy,
  onOpenRevisionResult,
  onRequestForkRevision,
  onRefreshViews,
}: StudioBranchBoardProps) {
  const [announce, setAnnounce] = useState("");

  // Graph state -------------------------------------------------------------
  const [graph, setGraph] = useState<StudioBranchGraph | null>(null);
  const [graphError, setGraphError] = useState<string | null>(null);
  const [graphBusy, setGraphBusy] = useState(false);
  const [graphFocus, setGraphFocus] = useState<string | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [graphFocusIndex, setGraphFocusIndex] = useState(0);
  const graphSeq = useRef(0);
  const graphNodeRefs = useRef(new Map<string, HTMLDivElement | null>());

  // Compare state -----------------------------------------------------------
  const [compareLeft, setCompareLeft] = useState<string | null>(null);
  const [compareRight, setCompareRight] = useState<string | null>(null);
  const [compareResult, setCompareResult] = useState<{
    left: string;
    right: string;
    result: StudioBranchCompare;
  } | null>(null);
  const [compareError, setCompareError] = useState<string | null>(null);
  const [compareBusy, setCompareBusy] = useState(false);
  const compareSeq = useRef(0);

  // Merge state -------------------------------------------------------------
  const [donorNodeId, setDonorNodeId] = useState<string | null>(null);
  const [donorTitle, setDonorTitle] = useState<string | null>(null);
  const [donorRevision, setDonorRevision] = useState<string | null>(null);
  const [donorItems, setDonorItems] = useState<StudioItem[]>([]);
  const [donorError, setDonorError] = useState<string | null>(null);
  const [donorBusy, setDonorBusy] = useState(false);
  const donorSeq = useRef(0);
  const [mergeSelected, setMergeSelected] = useState<number[]>([]);
  const [mergeFocus, setMergeFocus] = useState(-1);
  const [insertAt, setInsertAt] = useState(() => String(draftItems.length + 1));
  const [preview, setPreview] = useState<{ key: string; result: StudioBranchMerge } | null>(null);
  const [mergeResult, setMergeResult] = useState<StudioBranchMerge | null>(null);
  const [mergeError, setMergeError] = useState<string | null>(null);
  const [mergeNotice, setMergeNotice] = useState<string | null>(null);
  const [mergeBusy, setMergeBusy] = useState(false);
  const mergeSeq = useRef(0);
  const [versionName, setVersionName] = useState("");
  const [saveConfirm, setSaveConfirm] = useState<{ name: string; head: string } | null>(null);
  const [saveBusy, setSaveBusy] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [saveMessage, setSaveMessage] = useState<string | null>(null);

  // Workspace checkpoint state ---------------------------------------------
  const [workspaceTarget, setWorkspaceTarget] = useState<string | null>(null);
  const [workspaceLinks, setWorkspaceLinks] = useState<StudioBranchWorkspaceLink[] | null>(null);
  const [workspaceCount, setWorkspaceCount] = useState(0);
  const [workspaceScope, setWorkspaceScope] = useState<"all" | "target">("all");
  const [workspaceError, setWorkspaceError] = useState<string | null>(null);
  const [workspaceNotice, setWorkspaceNotice] = useState<string | null>(null);
  const [workspaceBusy, setWorkspaceBusy] = useState(false);
  const [checkpointInput, setCheckpointInput] = useState("");
  const workspaceSeq = useRef(0);

  const graphNodes = useMemo(() => graph?.nodes ?? [], [graph]);
  const nodeById = useMemo(
    () => new Map(graphNodes.map((node) => [node.id, node])),
    [graphNodes],
  );
  const layout = useMemo(() => (graph ? layoutBranchGraph(graph) : null), [graph]);
  const visibleNodes = layout?.nodes ?? [];
  const selectedNode = selectedNodeId ? nodeById.get(selectedNodeId) ?? null : null;
  const selectedSelector = selectedNode ? versionSelectorForNode(selectedNode) : null;
  const selectedFocus = selectedNode ? graphFocusForNode(selectedNode) : null;
  const compareStale = Boolean(
    compareResult && (compareResult.left !== compareLeft || compareResult.right !== compareRight),
  );
  const effectiveWorkspaceTarget = workspaceTarget ?? `revision:${draftRevision}`;

  function labelForNodeId(id: string): string {
    const node = nodeById.get(id);
    return node ? branchNodeTitle(node) : id;
  }

  function selectorLabel(selector: string): string {
    return describeSelector(selector, graphNodes);
  }

  // Graph loading -----------------------------------------------------------
  async function loadGraphState(
    focus?: { branch?: string; revision?: string },
    focusLabel?: string,
  ) {
    const seq = ++graphSeq.current;
    setGraphBusy(true);
    setGraphError(null);
    try {
      const payload: StudioBranchGraphRequest = {
        op: "branch_graph",
        ...(focus ?? {}),
      };
      const result = await studioApi<StudioBranchGraph>(payload);
      if (seq !== graphSeq.current) return;
      setGraph(result);
      setGraphFocus(focus ? (focusLabel ?? result.focus ?? "focused component") : null);
      setSelectedNodeId((current) => {
        if (current && result.nodes.some((node) => node.id === current)) return current;
        const first = result.nodes[0];
        return first ? first.id : null;
      });
      setAnnounce(
        `Loaded branch graph: ${result.nodes.length} node(s), ${result.edges.length} edge(s)${focus ? " in focused component" : ""}.`,
      );
    } catch (cause) {
      if (seq !== graphSeq.current) return;
      setGraphError(errorMessage(cause, "Could not load the branch graph"));
    } finally {
      if (seq === graphSeq.current) setGraphBusy(false);
    }
  }

  useEffect(() => {
    void loadGraphState();
    void loadWorkspaceState("all");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [source]);

  useEffect(() => {
    if (visibleNodes.length === 0) {
      setGraphFocusIndex(0);
      return;
    }
    setGraphFocusIndex((current) => Math.min(Math.max(current, 0), visibleNodes.length - 1));
  }, [visibleNodes.length]);

  useEffect(() => {
    const node = visibleNodes[graphFocusIndex];
    if (!node) return;
    const element = graphNodeRefs.current.get(node.id);
    element?.scrollIntoView?.({ block: "nearest" });
  }, [graphFocusIndex, visibleNodes]);

  useEffect(() => {
    setInsertAt(String(draftItems.length + 1));
  }, [draftRevision, draftItems.length]);

  function selectNode(nodeId: string) {
    setSelectedNodeId(nodeId);
    const index = visibleNodes.findIndex((node) => node.id === nodeId);
    if (index >= 0) setGraphFocusIndex(index);
    const node = nodeById.get(nodeId);
    if (node) setAnnounce(`Selected ${branchNodeTitle(node)}.`);
  }

  function handleGraphKeyDown(event: ReactKeyboardEvent<HTMLDivElement>) {
    if (event.target !== event.currentTarget) {
      const target = event.target as HTMLElement;
      if (target.closest("button,input,a,select") !== null) return;
    }
    const intent = graphKeyIntent({
      key: event.key,
      shiftKey: event.shiftKey,
      ctrlKey: event.ctrlKey,
      metaKey: event.metaKey,
      altKey: event.altKey,
      count: visibleNodes.length,
      focus: graphFocusIndex,
    });
    if (!intent) return;
    event.preventDefault();
    if (intent.type === "focus") {
      setGraphFocusIndex(intent.index);
      const node = visibleNodes[intent.index];
      if (node) setAnnounce(`Graph focus: ${branchNodeTitle(node)}.`);
      return;
    }
    if (intent.type === "select") {
      const node = visibleNodes[intent.index];
      if (node) selectNode(node.id);
      return;
    }
    if (intent.type === "clear") {
      setGraphFocusIndex(0);
      setAnnounce("Cleared graph focus.");
    }
  }

  // Compare -----------------------------------------------------------------
  function setCompareSide(side: "left" | "right", selector: string) {
    if (side === "left") setCompareLeft(selector);
    else setCompareRight(selector);
    setCompareError(null);
    setAnnounce(
      `Set ${side} side to ${selectorLabel(selector)}. Choose the other side and run Compare.`,
    );
  }

  function swapCompareSides() {
    setCompareLeft(compareRight);
    setCompareRight(compareLeft);
    setCompareError(null);
  }

  function clearCompare() {
    compareSeq.current += 1;
    setCompareLeft(null);
    setCompareRight(null);
    setCompareResult(null);
    setCompareError(null);
    setCompareBusy(false);
  }

  async function runCompare() {
    if (!compareLeft || !compareRight || compareBusy) return;
    const left = compareLeft;
    const right = compareRight;
    const seq = ++compareSeq.current;
    setCompareBusy(true);
    setCompareError(null);
    try {
      const result = await studioApi<StudioBranchCompare>({
        op: "branch_compare",
        left,
        right,
      });
      if (seq !== compareSeq.current) return;
      setCompareResult({ left, right, result });
      setAnnounce(
        `Compared ${selectorLabel(left)} with ${selectorLabel(right)}: ${relationshipLabel(result.relationship)}.`,
      );
    } catch (cause) {
      if (seq !== compareSeq.current) return;
      setCompareError(errorMessage(cause, "Could not compare these branches"));
    } finally {
      if (seq === compareSeq.current) setCompareBusy(false);
    }
  }

  // Merge -------------------------------------------------------------------
  async function loadDonor(nodeId: string | null) {
    const seq = ++donorSeq.current;
    setDonorNodeId(nodeId);
    setMergeError(null);
    setDonorError(null);
    setMergeNotice(null);
    setPreview(null);
    setMergeSelected([]);
    setMergeFocus(-1);
    if (!nodeId) {
      setDonorTitle(null);
      setDonorRevision(null);
      setDonorItems([]);
      setDonorBusy(false);
      return;
    }
    const node = nodeById.get(nodeId) ?? null;
    if (!node || !node.revision) {
      setDonorTitle(node ? branchNodeTitle(node) : null);
      setDonorRevision(null);
      setDonorItems([]);
      setDonorError("The selected node has no immutable revision to merge from.");
      return;
    }
    const revision = node.revision;
    setDonorTitle(branchNodeTitle(node));
    setDonorRevision(revision);
    setDonorItems([]);
    setDonorBusy(true);
    try {
      const result = await studioApi<StudioItems>({ op: "show", revision });
      if (seq !== donorSeq.current) return;
      setDonorItems(result.items);
      setMergeFocus(result.items.length > 0 ? 0 : -1);
      setAnnounce(
        `Loaded ${result.items.length} donor turn(s) from ${revisionLabel(revision)}. Select exact turns to merge.`,
      );
    } catch (cause) {
      if (seq !== donorSeq.current) return;
      setDonorError(errorMessage(cause, "Could not load the donor revision"));
    } finally {
      if (seq === donorSeq.current) setDonorBusy(false);
    }
  }

  const insertNumber = parseInsertPosition(insertAt, draftItems.length);
  const currentMerge = donorRevision && donorItems.length > 0
    ? validateMergeSelection({
        baseRevision: draftRevision,
        donorRevision,
        baseItemCount: draftItems.length,
        donorItemCount: donorItems.length,
        selected: mergeSelected,
        at: insertNumber ?? Number.NaN,
      })
    : null;
  const currentMergeKey = currentMerge?.ok ? currentMerge.key : null;
  const previewStale = Boolean(
    preview && !isMergePreviewCurrent(preview, currentMergeKey),
  );
  const mergeSelectionError = currentMerge && !currentMerge.ok ? currentMerge.error : null;

  async function previewMerge() {
    if (mergeBusy || busy) return;
    if (!currentMerge) {
      setMergeError("Choose a donor branch or revision and load its turns first.");
      return;
    }
    if (!currentMerge.ok) {
      setMergeError(currentMerge.error);
      return;
    }
    const plan = currentMerge;
    const seq = ++mergeSeq.current;
    setMergeBusy(true);
    setMergeError(null);
    setMergeNotice(null);
    try {
      const result = await studioApi<StudioBranchMerge>({
        op: "branch_merge",
        base: plan.baseRevision,
        sources: [{ revision: plan.donorRevision, indices: plan.indices, at: plan.at }],
        preview: true,
      });
      if (seq !== mergeSeq.current) return;
      if (result.base.revision !== plan.baseRevision) {
        setMergeError("The daemon resolved a different base revision; preview discarded.");
        return;
      }
      setPreview({ key: plan.key, result });
      setAnnounce(
        `Previewed merge of ${plan.indices.length} turn(s) into ${revisionLabel(result.revision)}; nothing was written.`,
      );
    } catch (cause) {
      if (seq !== mergeSeq.current) return;
      setMergeError(errorMessage(cause, "Could not preview the merge"));
    } finally {
      if (seq === mergeSeq.current) setMergeBusy(false);
    }
  }

  async function applyMerge() {
    if (mergeBusy || busy) return;
    if (!preview || !currentMerge || !currentMerge.ok || !isMergePreviewCurrent(preview, currentMergeKey)) {
      setMergeError(
        "Inputs changed since the preview. Run Preview merge again before applying; the draft was not changed.",
      );
      return;
    }
    const plan = currentMerge;
    const previewResult = preview.result;
    setMergeBusy(true);
    setMergeError(null);
    setMergeNotice(null);
    try {
      const result = await studioApi<StudioBranchMerge>({
        op: "branch_merge",
        base: plan.baseRevision,
        sources: [{ revision: plan.donorRevision, indices: plan.indices, at: plan.at }],
        preview: false,
        preview_revision: previewResult.revision,
      });
      if (result.revision !== previewResult.revision) {
        setMergeError(
          `The applied revision ${revisionLabel(result.revision)} did not match the previewed revision ${revisionLabel(previewResult.revision)}.`,
        );
      }
      setPreview(null);
      setMergeResult(result);
      setSaveConfirm(null);
      setSaveError(null);
      setSaveMessage(null);
      setMergeNotice(
        `Applied merge revision ${revisionLabel(result.revision)} (${result.item_count} item(s)). Your ${active} draft was not replaced until you choose an action below.`,
      );
      setAnnounce(`Applied merge producing revision ${revisionLabel(result.revision)}.`);
      void loadGraphState();
    } catch (cause) {
      const message = errorMessage(cause, "Could not apply the merge");
      setMergeError(message);
      if (/stale|conflict/i.test(message)) setPreview(null);
      setAnnounce("Merge apply was rejected; the draft was not changed.");
    } finally {
      setMergeBusy(false);
    }
  }

  async function saveResultVersion(name: string, confirmedHead: string | null | undefined) {
    if (!mergeResult || saveBusy) return;
    const revision = mergeResult.revision;
    setSaveBusy(true);
    setSaveError(null);
    setSaveMessage(null);
    try {
      const fresh = await studioApi<StudioView[]>({ op: "views" });
      const existing = fresh.find((view) => view.name === name);
      if (confirmedHead === undefined && existing && existing.revision !== revision) {
        setSaveConfirm({ name, head: existing.revision });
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
      onRefreshViews();
      setSaveConfirm(null);
      setSaveMessage(
        `Saved view "${name}" at ${revisionLabel(saved.revision)}. The ${active} draft was not replaced.`,
      );
      setAnnounce(`Saved named version ${name}.`);
    } catch (cause) {
      setSaveConfirm(null);
      setSaveError(errorMessage(cause, "Could not save the named version"));
      onRefreshViews();
    } finally {
      setSaveBusy(false);
    }
  }

  function requestSaveResultVersion() {
    if (!mergeResult || saveBusy) return;
    const validated = validateVersionName(versionName);
    if (!validated.ok) {
      setSaveError(validated.error);
      return;
    }
    void saveResultVersion(validated.name, undefined);
  }

  // Workspace checkpoints ---------------------------------------------------
  async function loadWorkspaceState(
    scope: "all" | "target",
    targetOverride?: string,
  ) {
    const seq = ++workspaceSeq.current;
    const target = targetOverride ?? effectiveWorkspaceTarget;
    setWorkspaceBusy(true);
    setWorkspaceError(null);
    try {
      const payload: StudioBranchWorkspaceRequest = scope === "all"
        ? { op: "branch_workspace", action: "list" }
        : { op: "branch_workspace", action: "list", target };
      const result = await studioApi<StudioBranchWorkspaceList>(payload);
      if (seq !== workspaceSeq.current) return;
      setWorkspaceLinks(result.links);
      setWorkspaceCount(result.count);
      setWorkspaceScope(scope);
    } catch (cause) {
      if (seq !== workspaceSeq.current) return;
      setWorkspaceError(errorMessage(cause, "Could not list workspace checkpoints"));
    } finally {
      if (seq === workspaceSeq.current) setWorkspaceBusy(false);
    }
  }

  function chooseWorkspaceTarget(selector: string | null) {
    setWorkspaceTarget(selector);
    const next = selector ?? `revision:${draftRevision}`;
    setAnnounce(`Workspace checkpoint target: ${selectorLabel(next)}.`);
  }

  async function linkCheckpoint() {
    if (workspaceBusy || busy) return;
    const checkpoint = checkpointInput.trim();
    if (!checkpoint) {
      setWorkspaceError("Enter a workspace checkpoint id to link.");
      return;
    }
    const target = effectiveWorkspaceTarget;
    setWorkspaceBusy(true);
    setWorkspaceError(null);
    setWorkspaceNotice(null);
    try {
      const result = await studioApi<StudioBranchWorkspaceLinkResult>({
        op: "branch_workspace",
        action: "link",
        checkpoint,
        target,
      });
      setCheckpointInput("");
      setWorkspaceNotice(
        `${result.created ? "Linked" : "Refreshed link for"} checkpoint ${result.checkpoint} to ${selectorLabel(target)}. No files were written or restored.`,
      );
      setAnnounce(`Linked workspace checkpoint ${result.checkpoint}.`);
      await loadWorkspaceState(workspaceScope === "target" ? "target" : "all", workspaceScope === "target" ? target : undefined);
    } catch (cause) {
      setWorkspaceError(errorMessage(cause, "Could not link the workspace checkpoint"));
    } finally {
      setWorkspaceBusy(false);
    }
  }

  async function unlinkCheckpoint(link: StudioBranchWorkspaceLink) {
    if (workspaceBusy || busy) return;
    const selector = workspaceSelectorForLink(link);
    if (!selector) {
      setWorkspaceError("This checkpoint link has an unsupported target and cannot be unlinked here.");
      return;
    }
    const target = effectiveWorkspaceTarget;
    setWorkspaceBusy(true);
    setWorkspaceError(null);
    setWorkspaceNotice(null);
    try {
      const result = await studioApi<StudioBranchWorkspaceUnlinkResult>({
        op: "branch_workspace",
        action: "unlink",
        checkpoint: link.checkpoint,
        target: selector,
      });
      setWorkspaceNotice(
        `Unlinked checkpoint ${result.checkpoint} from ${selectorLabel(selector)} (${result.removed} association(s) removed). No files were written or restored.`,
      );
      setAnnounce(`Unlinked workspace checkpoint ${result.checkpoint}.`);
      await loadWorkspaceState(workspaceScope === "target" ? "target" : "all", workspaceScope === "target" ? target : undefined);
    } catch (cause) {
      setWorkspaceError(errorMessage(cause, "Could not unlink the workspace checkpoint"));
    } finally {
      setWorkspaceBusy(false);
    }
  }

  // Render ------------------------------------------------------------------
  const donorOptions = graphNodes.filter(
    (node) => typeof node.revision === "string" && node.revision.length > 0
      && (node.kind === "branch" || node.kind === "revision"),
  );
  const donorMissingFromOptions = Boolean(
    donorNodeId && !donorOptions.some((node) => node.id === donorNodeId),
  );
  const compare = compareResult?.result ?? null;
  const forkPoints = compare ? compareForkPoints(compare) : [];
  const forkPointLabel = compare ? compareForkSummary(compare) : "";
  const changedSources = compare ? compareSourceChanges(compare) : [];

  return (
    <section
      id="studio-branch-board"
      className="border border-rule bg-card"
      aria-label="Branch management"
    >
      <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
        <GitFork className="h-3.5 w-3.5 text-muted" />
        <h2 className="text-xs font-semibold">Branches</h2>
        <span className="font-mono text-[10px] text-muted">
          {graph ? `${graph.node_count} node(s) · ${graph.edge_count} edge(s)` : "lineage not loaded"}
        </span>
        <span className="ml-auto flex flex-wrap items-center gap-1">
          <Button
            size="sm"
            variant="outline"
            onClick={() => void loadGraphState()}
            disabled={graphBusy}
          >
            {graphBusy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <RefreshCw className="h-3.5 w-3.5" />}
            Refresh graph
          </Button>
        </span>
      </div>
      <p className="sr-only" role="status" aria-live="polite">{announce}</p>

      <div className="space-y-3 p-3">
        {/* ------------------------------------------------------------ */}
        {/* Graph                                                        */}
        {/* ------------------------------------------------------------ */}
        <section className="border border-rule" aria-label="Branch lineage graph">
          <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
            <ListTree className="h-3.5 w-3.5 text-muted" />
            <h3 className="text-[11px] font-semibold">Lineage graph</h3>
            {graphFocus ? (
              <span className="border border-rule px-1.5 py-0.5 text-[9px] uppercase text-muted">
                Focused: {graphFocus}
              </span>
            ) : (
              <span className="text-[10px] text-muted">All components</span>
            )}
            {graphFocus ? (
              <Button
                size="sm"
                variant="outline"
                className="ml-auto"
                onClick={() => void loadGraphState()}
                disabled={graphBusy}
              >
                Show full graph
              </Button>
            ) : null}
          </div>

          <div className="space-y-2 p-3">
            {graphError ? (
              <div role="alert" className="flex flex-wrap items-center gap-2 border border-danger/40 bg-danger/5 px-2 py-1.5 text-[10px] text-danger">
                <span className="min-w-0 flex-1 break-words">{graphError}</span>
                <Button size="sm" variant="outline" onClick={() => void loadGraphState()} disabled={graphBusy}>
                  Retry
                </Button>
              </div>
            ) : null}

            {!graph && graphBusy ? (
              <p className="flex items-center gap-1.5 text-[10px] text-muted">
                <Loader2 className="h-3 w-3 animate-spin" /> Loading lineage graph…
              </p>
            ) : null}

            {graph && graph.nodes.length === 0 ? (
              <div className="border border-dashed border-rule px-3 py-4 text-[10px] text-muted">
                No lineage nodes yet. Capture a session revision, save a named view, or create a local branch from the
                workbench to start the branch graph.
              </div>
            ) : null}

            {graph && graph.nodes.length > 0 && layout ? (
              <>
                {layout.truncated ? (
                  <p role="note" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                    Large graph constrained: showing {layout.nodes.length} of {layout.totalNodes} node(s) and{" "}
                    {layout.edges.length} of {layout.totalEdges} edge(s). Select a branch or revision node and choose
                    &ldquo;Focus component&rdquo; to narrow the view.
                  </p>
                ) : null}
                {graph.cycles.length > 0 || graph.duplicates.length > 0 ? (
                  <p role="note" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                    Lineage guard: {graph.cycles.length} cycle(s), {graph.duplicates.length} duplicate edge(s). Cycles
                    are reported and layout stops at cycle edges.
                  </p>
                ) : null}
                {graph.warnings.length > 0 ? (
                  <ul className="space-y-0.5 text-[10px] text-muted">
                    {graph.warnings.slice(0, 5).map((warning, index) => (
                      <li key={`${warning}-${index}`} className="break-words">Warning: {warning}</li>
                    ))}
                    {graph.warnings.length > 5 ? (
                      <li>…and {graph.warnings.length - 5} more warning(s).</li>
                    ) : null}
                  </ul>
                ) : null}

                <div
                  tabIndex={0}
                  role="listbox"
                  aria-label="Lineage nodes. Arrow keys or j/k move, Home or End jump, Enter or Space selects."
                  aria-activedescendant={
                    visibleNodes[graphFocusIndex] ? `branch-node-${graphFocusIndex}` : undefined
                  }
                  onKeyDown={handleGraphKeyDown}
                  className="max-h-72 overflow-y-auto border border-rule bg-paper focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                >
                  {visibleNodes.map((node, index) => {
                    const depth = layout.depthById[node.id] ?? 0;
                    const selected = selectedNodeId === node.id;
                    const focused = graphFocusIndex === index;
                    const workspaceCountForNode = node.workspace_checkpoints?.length ?? 0;
                    return (
                      <div
                        key={node.id}
                        id={`branch-node-${index}`}
                        ref={(element) => {
                          if (element) graphNodeRefs.current.set(node.id, element);
                          else graphNodeRefs.current.delete(node.id);
                        }}
                        role="option"
                        aria-selected={selected}
                        tabIndex={-1}
                        onClick={() => selectNode(node.id)}
                        className={cn(
                          "cursor-pointer border-b border-rule/60 px-2 py-1.5 font-mono text-[10px] last:border-b-0",
                          focused && "bg-surface",
                          selected && "bg-accent/10",
                          focused && "ring-1 ring-inset ring-accent",
                        )}
                      >
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span aria-hidden="true" className="whitespace-pre text-muted">
                            {"  ".repeat(Math.min(depth, 12))}{depth > 0 ? "└─ " : ""}
                          </span>
                          <span className="border border-rule px-1 text-[9px] uppercase text-muted">
                            {node.kind}
                          </span>
                          <span className="min-w-0 break-all text-ink">{branchNodeTitle(node)}</span>
                          {node.local_only ? (
                            <span className="border border-rule px-1 text-[9px] text-muted">local-only</span>
                          ) : null}
                          {node.available === false ? (
                            <span className="border border-rule px-1 text-[9px] text-muted">not in archive</span>
                          ) : null}
                          {typeof node.item_count === "number" ? (
                            <span className="text-[9px] text-muted">{node.item_count} item(s)</span>
                          ) : null}
                          {node.sources && node.sources.length > 0 ? (
                            <span className="text-[9px] text-muted">{node.sources.length} source(s)</span>
                          ) : null}
                          {node.views && node.views.length > 0 ? (
                            <span className="text-[9px] text-muted">view {node.views.join(", ")}</span>
                          ) : null}
                          {node.checkpoints && node.checkpoints.length > 0 ? (
                            <span className="text-[9px] text-muted">checkpoint {node.checkpoints.join(", ")}</span>
                          ) : null}
                          {workspaceCountForNode > 0 ? (
                            <span className="text-[9px] text-muted">{workspaceCountForNode} workspace link(s)</span>
                          ) : null}
                        </div>
                        {node.parents.length > 1 ? (
                          <div className="mt-0.5 truncate text-[9px] text-muted">
                            {node.parents.length} parents · multi-parent node
                          </div>
                        ) : node.kind === "revision" && node.revision ? (
                          <div className="mt-0.5 truncate text-[9px] text-muted">
                            {revisionLabel(node.revision)}
                          </div>
                        ) : null}
                      </div>
                    );
                  })}
                </div>

                <p id="branch-graph-help" className="text-[10px] text-muted">
                  Keyboard: focus the list, Arrow keys or j/k move, Home/End jump, Enter or Space selects a node.{" "}
                  {layout.truncated
                    ? `${layout.hiddenNodes} node(s) and ${layout.hiddenEdges} edge(s) hidden by the large-graph limit.`
                    : "All nodes are visible."}
                </p>

                <div className="text-[10px] font-medium text-muted">
                  Edges ({layout.edges.length}
                  {layout.hiddenEdges > 0 ? ` of ${layout.totalEdges}` : ""})
                </div>
                {layout.edges.length === 0 ? (
                  <p className="text-[10px] text-muted">No visible edges in this window.</p>
                ) : (
                  <ul className="max-h-36 overflow-y-auto divide-y divide-rule border border-rule">
                    {layout.edges.map((edge, index) => (
                      <li
                        key={`${edge.from}-${edge.to}-${edge.relation}-${index}`}
                        className="break-all px-2 py-1 font-mono text-[9px] text-muted"
                      >
                        {branchEdgeSummary(edge, labelForNodeId)}
                      </li>
                    ))}
                  </ul>
                )}

                <div className="border border-rule bg-surface/50 p-2">
                  <div className="flex flex-wrap items-center gap-1">
                    <h4 className="text-[10px] font-semibold">Selected node</h4>
                    {selectedNode ? (
                      <code className="min-w-0 break-all font-mono text-[9px] text-muted">
                        {selectedNode.id}
                      </code>
                    ) : null}
                  </div>
                  {!selectedNode ? (
                    <p className="mt-1 text-[10px] text-muted">
                      Click a node or move with the keyboard and press Enter to inspect its sources and actions.
                    </p>
                  ) : (
                    <div className="mt-1 space-y-1.5">
                      <div className="text-[10px] text-ink">{branchNodeTitle(selectedNode)}</div>
                      <div className="grid grid-cols-1 gap-1 text-[10px] text-muted sm:grid-cols-2">
                        <div className="min-w-0 break-all">
                          Kind: <span className="text-ink">{selectedNode.kind}</span>
                          {selectedNode.canonical_id ? (
                            <> · id {selectedNode.canonical_id}</>
                          ) : null}
                        </div>
                        <div className="min-w-0 break-all">
                          Revision:{" "}
                          <span className="font-mono text-ink">
                            {selectedNode.revision ?? selectedNode.snapshot_revision ?? "—"}
                          </span>
                        </div>
                        {typeof selectedNode.item_count === "number" ? (
                          <div>Items: {selectedNode.item_count}</div>
                        ) : null}
                        {selectedNode.available !== undefined ? (
                          <div>
                            {selectedNode.available ? "Available in local archive" : "Not present in local archive"}
                          </div>
                        ) : null}
                      </div>

                      <div className="text-[10px]">
                        <span className="font-medium">Sources</span>
                        {selectedNode.sources && selectedNode.sources.length > 0 ? (
                          <ul className="mt-0.5 space-y-0.5 border-l-2 border-rule pl-2 font-mono text-[9px] text-muted">
                            {selectedNode.sources.map((sourceRef, index) => (
                              <li key={`${sourceRef.source}-${sourceRef.revision}-${index}`} className="break-all">
                                {sourceRef.source} @ {revisionLabel(sourceRef.revision)} ·{" "}
                                {sourceRef.items} item(s)
                              </li>
                            ))}
                          </ul>
                        ) : (
                          <span className="text-muted"> — none recorded on this node.</span>
                        )}
                      </div>

                      {selectedNode.workspace_checkpoints && selectedNode.workspace_checkpoints.length > 0 ? (
                        <div className="text-[10px]">
                          <span className="font-medium">Workspace checkpoint links</span>
                          <ul className="mt-0.5 space-y-0.5 border-l-2 border-rule pl-2 font-mono text-[9px] text-muted">
                            {selectedNode.workspace_checkpoints.map((ref, index) => (
                              <li key={`${ref.checkpoint}-${ref.source}-${index}`} className="break-all">
                                {ref.checkpoint}
                                {ref.label ? ` · ${ref.label}` : ""} · {ref.source} · target{" "}
                                {ref.target_kind}:{ref.target_id}
                                {ref.revision ? ` @ ${revisionLabel(ref.revision)}` : ""}
                              </li>
                            ))}
                          </ul>
                        </div>
                      ) : null}

                      <div className="grid grid-cols-1 gap-1 text-[10px] text-muted sm:grid-cols-2">
                        <div className="min-w-0 break-all">
                          Parents:{" "}
                          {selectedNode.parents.length === 0
                            ? "none (root)"
                            : selectedNode.parents.slice(0, MAX_LISTED_REFS).map(labelForNodeId).join(" · ")}
                          {selectedNode.parents.length > MAX_LISTED_REFS
                            ? ` · +${selectedNode.parents.length - MAX_LISTED_REFS} more`
                            : ""}
                        </div>
                        <div className="min-w-0 break-all">
                          Children:{" "}
                          {selectedNode.children.length === 0
                            ? "none"
                            : selectedNode.children.slice(0, MAX_LISTED_REFS).map(labelForNodeId).join(" · ")}
                          {selectedNode.children.length > MAX_LISTED_REFS
                            ? ` · +${selectedNode.children.length - MAX_LISTED_REFS} more`
                            : ""}
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-1">
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!selectedSelector}
                          title={
                            selectedSelector
                              ? "Use this node as the left side of Compare"
                              : "Only branch and revision nodes can be compared"
                          }
                          onClick={() => {
                            if (selectedSelector) setCompareSide("left", selectedSelector);
                          }}
                        >
                          Set as left
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!selectedSelector}
                          title={
                            selectedSelector
                              ? "Use this node as the right side of Compare"
                              : "Only branch and revision nodes can be compared"
                          }
                          onClick={() => {
                            if (selectedSelector) setCompareSide("right", selectedSelector);
                          }}
                        >
                          Set as right
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!selectedFocus || graphBusy}
                          title={
                            selectedFocus
                              ? "Reload the graph for the connected component containing this node"
                              : "Only branch and revision nodes can narrow the graph"
                          }
                          onClick={() => {
                            if (selectedFocus) {
                              void loadGraphState(selectedFocus, branchNodeTitle(selectedNode));
                            }
                          }}
                        >
                          <Focus className="h-3.5 w-3.5" /> Focus component
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!selectedNode?.revision || donorBusy}
                          title={
                            selectedNode?.revision
                              ? "Load this node's revision as the merge donor"
                              : "This node has no revision to merge from"
                          }
                          onClick={() => void loadDonor(selectedNode.id)}
                        >
                          <GitMerge className="h-3.5 w-3.5" /> Use as merge donor
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={!selectedSelector || workspaceBusy}
                          title={
                            selectedSelector
                              ? "Show workspace checkpoint links for this node"
                              : "Only branch and revision nodes can be checkpoint targets"
                          }
                          onClick={() => {
                            if (!selectedSelector) return;
                            chooseWorkspaceTarget(selectedSelector);
                            void loadWorkspaceState("target", selectedSelector);
                            if (typeof document !== "undefined") {
                              document
                                .getElementById("studio-workspace-panel")
                                ?.scrollIntoView?.({ block: "nearest" });
                            }
                          }}
                        >
                          <FolderGit2 className="h-3.5 w-3.5" /> Checkpoints here
                        </Button>
                      </div>
                    </div>
                  )}
                </div>
              </>
            ) : null}
          </div>
        </section>

        <div className="grid grid-cols-1 gap-3 xl:grid-cols-2">
          {/* ---------------------------------------------------------- */}
          {/* Compare                                                    */}
          {/* ---------------------------------------------------------- */}
          <section className="border border-rule" aria-label="Compare branches">
            <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
              <GitCompare className="h-3.5 w-3.5 text-muted" />
              <h3 className="text-[11px] font-semibold">Compare branches</h3>
              <Button
                size="sm"
                variant="outline"
                className="ml-auto"
                onClick={() => void runCompare()}
                disabled={compareBusy || !compareLeft || !compareRight}
              >
                {compareBusy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Play className="h-3.5 w-3.5" />}
                Compare
              </Button>
            </div>
            <div className="space-y-2 p-3">
              <div className="grid grid-cols-1 gap-1.5 text-[10px] sm:grid-cols-2">
                {(["left", "right"] as const).map((side) => {
                  const selector = side === "left" ? compareLeft : compareRight;
                  return (
                    <div key={side} className="min-w-0 border border-rule px-2 py-1.5">
                      <div className="flex items-center gap-1">
                        <span className="text-[9px] uppercase text-muted">{side}</span>
                        <button
                          type="button"
                          aria-label={`Clear ${side} compare selection`}
                          className="ml-auto rounded-sm p-0.5 text-muted hover:bg-surface hover:text-ink"
                          onClick={() => {
                            if (side === "left") setCompareLeft(null);
                            else setCompareRight(null);
                            setCompareError(null);
                          }}
                          disabled={!selector}
                        >
                          <X className="h-3 w-3" />
                        </button>
                      </div>
                      {selector ? (
                        <>
                          <div className="break-words text-ink">{selectorLabel(selector)}</div>
                          <code className="block break-all font-mono text-[9px] text-muted">{selector}</code>
                        </>
                      ) : (
                        <div className="text-muted">Select a branch or revision node and use Set as {side}.</div>
                      )}
                    </div>
                  );
                })}
              </div>
              <div className="flex flex-wrap items-center gap-1">
                <Button
                  size="sm"
                  variant="outline"
                  onClick={swapCompareSides}
                  disabled={!compareLeft || !compareRight}
                >
                  Swap sides
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={clearCompare}
                  disabled={!compareLeft && !compareRight && !compareResult}
                >
                  Clear comparison
                </Button>
              </div>
              {compareError ? (
                <p role="alert" className="border border-danger/40 bg-danger/5 px-2 py-1 text-[10px] text-danger">
                  {compareError}
                </p>
              ) : null}
              {compareBusy ? (
                <p className="flex items-center gap-1.5 text-[10px] text-muted">
                  <Loader2 className="h-3 w-3 animate-spin" /> Comparing…
                </p>
              ) : null}
              {!compareResult && !compareBusy && !compareError ? (
                <p className="text-[10px] text-muted">
                  Pick two branch or revision nodes from the graph. Only immutable revision and branch selectors are sent;
                  no view or checkpoint alias can shift underneath the comparison.
                </p>
              ) : null}
              {compare ? (
                <div className="space-y-2">
                  {compareStale ? (
                    <p role="alert" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                      The left or right selection changed after this comparison. Run Compare again to refresh it.
                    </p>
                  ) : null}
                  <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                    <span className="border border-ink bg-ink px-1.5 py-0.5 text-[9px] uppercase text-paper">
                      {compare.relationship}
                    </span>
                    <span className="text-ink">{relationshipLabel(compare.relationship)}</span>
                  </div>
                  <div className="text-[10px] text-muted">
                    {forkPointLabel}
                  </div>
                  <div className="grid grid-cols-1 gap-1 text-[10px] sm:grid-cols-2">
                    <div className="min-w-0">
                      <div className="font-medium">Fork points ({forkPoints.length})</div>
                      {forkPoints.length === 0 ? (
                        <p className="text-muted">None.</p>
                      ) : (
                        <ul className="mt-0.5 space-y-0.5 font-mono text-[9px] text-muted">
                          {forkPoints.slice(0, MAX_LISTED_REFS).map((point, index) => (
                            <li key={`${point}-${index}`} className="break-all">
                              {selectorLabel(point)}
                            </li>
                          ))}
                          {forkPoints.length > MAX_LISTED_REFS ? (
                            <li>…and {forkPoints.length - MAX_LISTED_REFS} more</li>
                          ) : null}
                        </ul>
                      )}
                    </div>
                    <div className="min-w-0">
                      <div className="font-medium">Common ancestors ({compare.common_ancestors.length})</div>
                      {compare.common_ancestors.length === 0 ? (
                        <p className="text-muted">None.</p>
                      ) : (
                        <ul className="mt-0.5 space-y-0.5 font-mono text-[9px] text-muted">
                          {compare.common_ancestors.slice(0, MAX_LISTED_REFS).map((ancestor, index) => (
                            <li key={`${ancestor}-${index}`} className="break-all">
                              {selectorLabel(ancestor)}
                            </li>
                          ))}
                          {compare.common_ancestors.length > MAX_LISTED_REFS ? (
                            <li>…and {compare.common_ancestors.length - MAX_LISTED_REFS} more</li>
                          ) : null}
                        </ul>
                      )}
                    </div>
                  </div>

                  <div className="text-[10px]">
                    <div className="font-medium">
                      Sources {compare.source_changed ? "· source snapshot changed" : "· snapshots match on shared sources"}
                    </div>
                    {compare.common_sources.length === 0 ? (
                      <p className="text-muted">The two sides share no source snapshots.</p>
                    ) : (
                      <ul className="mt-1 space-y-1">
                        {compare.common_sources.slice(0, MAX_LISTED_REFS).map((entry, index) => (
                          <li
                            key={`${entry.source}-${index}`}
                            className="border border-rule px-2 py-1 font-mono text-[9px] text-muted"
                          >
                            <div className="flex flex-wrap items-center gap-1">
                              <span className="break-all text-ink">{entry.source}</span>
                              <span
                                className={cn(
                                  "border px-1 text-[9px] uppercase",
                                  entry.snapshots_match
                                    ? "border-rule text-muted"
                                    : "border-warn/60 text-warn",
                                )}
                              >
                                {entry.snapshots_match ? "match" : "changed"}
                              </span>
                            </div>
                            <div className="break-all">
                              left {entry.left_snapshots.map(revisionLabel).join(", ") || "—"}
                            </div>
                            <div className="break-all">
                              right {entry.right_snapshots.map(revisionLabel).join(", ") || "—"}
                            </div>
                          </li>
                        ))}
                        {compare.common_sources.length > MAX_LISTED_REFS ? (
                          <li className="text-[9px] text-muted">
                            …and {compare.common_sources.length - MAX_LISTED_REFS} more shared source(s).
                          </li>
                        ) : null}
                      </ul>
                    )}
                    {changedSources.length > 0 ? (
                      <p className="mt-1 text-warn">
                        {changedSources.length} shared source snapshot(s) differ between the two sides.
                      </p>
                    ) : null}
                  </div>

                  {compare.cycles.length > 0 || compare.duplicates.length > 0 ? (
                    <p className="text-[10px] text-warn">
                      Lineage guard: {compare.cycles.length} cycle(s), {compare.duplicates.length} duplicate edge(s).
                    </p>
                  ) : null}

                  <div>
                    <div className="text-[10px] font-medium">Differences</div>
                    {compare.diff ? (
                      <>
                        <p className="font-mono text-[9px] text-muted">
                          diff {diffSummary(compare.diff)}
                        </p>
                        <StudioDiffView
                          left={compare.diff.left}
                          right={compare.diff.right}
                          changes={compare.diff.changes}
                          stale={compareStale}
                        />
                      </>
                    ) : (
                      <p className="text-[10px] text-muted">
                        No revision-level diff is available for these nodes.
                      </p>
                    )}
                  </div>
                </div>
              ) : null}
            </div>
          </section>

          {/* ---------------------------------------------------------- */}
          {/* Merge                                                      */}
          {/* ---------------------------------------------------------- */}
          <section className="border border-rule" aria-label="Selective merge">
            <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
              <GitMerge className="h-3.5 w-3.5 text-muted" />
              <h3 className="text-[11px] font-semibold">Selective merge</h3>
              <span className="ml-auto font-mono text-[9px] text-muted">
                base {revisionLabel(draftRevision)} · {draftItems.length} item(s)
              </span>
            </div>
            <div className="space-y-2 p-3">
              <p className="text-[10px] text-muted">
                Base is the active {active} draft revision {revisionLabel(draftRevision)} (immutable). Choose a donor
                branch or revision, select exact donor turns and an insertion position, preview, then apply explicitly.
              </p>

              <div className="flex flex-wrap items-end gap-2">
                <label className="min-w-0 flex-1 text-[10px] text-muted">
                  Donor branch or revision
                  <select
                    aria-label="Merge donor branch or revision"
                    className="mt-0.5 h-7 w-full min-w-0 rounded-md border border-rule bg-paper px-2 text-[11px] text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                    value={donorNodeId ?? ""}
                    onChange={(event) => void loadDonor(event.target.value || null)}
                    disabled={donorBusy || mergeBusy}
                  >
                    <option value="">Select donor…</option>
                    {donorMissingFromOptions && donorNodeId ? (
                      <option value={donorNodeId}>{donorTitle ?? donorNodeId}</option>
                    ) : null}
                    {donorOptions.map((node) => (
                      <option key={node.id} value={node.id}>
                        {branchNodeTitle(node)} · {revisionLabel(node.revision ?? "")}
                      </option>
                    ))}
                  </select>
                </label>
                {donorRevision ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => void loadDonor(null)}
                    disabled={donorBusy || mergeBusy}
                  >
                    Clear donor
                  </Button>
                ) : null}
              </div>

              {donorOptions.length === 0 && !donorNodeId ? (
                <p className="text-[10px] text-muted">
                  No branch or revision nodes with an immutable revision are available yet.
                </p>
              ) : null}

              {donorError ? (
                <p role="alert" className="border border-danger/40 bg-danger/5 px-2 py-1 text-[10px] text-danger">
                  {donorError}
                </p>
              ) : null}
              {donorBusy ? (
                <p className="flex items-center gap-1.5 text-[10px] text-muted">
                  <Loader2 className="h-3 w-3 animate-spin" /> Loading donor turns…
                </p>
              ) : null}

              {donorRevision && !donorBusy && !donorError ? (
                <div className="space-y-2">
                  <div className="flex flex-wrap items-center gap-1">
                    <span className="text-[10px] font-medium">
                      Donor turns · {revisionLabel(donorRevision)}
                    </span>
                    <span className="font-mono text-[10px] text-muted">
                      {mergeSelected.length} of {donorItems.length} selected
                    </span>
                    <Button
                      size="sm"
                      variant="outline"
                      className="ml-auto"
                      onClick={() => setMergeSelected(allPositions(donorItems.length))}
                      disabled={donorItems.length === 0 || mergeBusy}
                    >
                      All
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => setMergeSelected([])}
                      disabled={mergeSelected.length === 0 || mergeBusy}
                    >
                      None
                    </Button>
                  </div>
                  <StudioItemList
                    items={donorItems}
                    selected={mergeSelected}
                    focus={mergeFocus}
                    busy={mergeBusy || donorBusy}
                    label={`Donor turns in revision ${revisionLabel(donorRevision)}`}
                    emptyMessage="This donor revision has no turns to merge."
                    className="max-h-56 border border-rule"
                    onStateChange={({ selected, focus }) => {
                      setMergeSelected(normalizeSelection(selected, donorItems.length));
                      setMergeFocus(focus);
                    }}
                    onAnnounce={setAnnounce}
                  />
                  <label className="block text-[10px] text-muted">
                    Insertion position (1..{draftItems.length + 1})
                    <Input
                      type="number"
                      min={1}
                      max={draftItems.length + 1}
                      step={1}
                      inputMode="numeric"
                      value={insertAt}
                      onChange={(event) => setInsertAt(event.target.value)}
                      aria-label="Merge insertion position"
                      aria-describedby="branch-merge-insert-help"
                      className="mt-0.5 h-7 w-28 font-mono"
                      disabled={mergeBusy}
                    />
                  </label>
                  <p id="branch-merge-insert-help" className="text-[10px] text-muted">
                    {describeInsertPosition(insertNumber, draftItems.length)}
                  </p>
                </div>
              ) : null}

              {mergeSelectionError && donorRevision && !donorBusy ? (
                <p className="text-[10px] text-muted" role="status">{mergeSelectionError}</p>
              ) : null}

              <div className="flex flex-wrap items-center gap-1">
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => void previewMerge()}
                  disabled={
                    mergeBusy || busy || donorBusy || !donorRevision
                    || donorItems.length === 0 || !currentMerge?.ok
                  }
                  title="Compute the merged revision and diff without writing anything"
                >
                  {mergeBusy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Eye className="h-3.5 w-3.5" />}
                  Preview merge
                </Button>
                <Button
                  size="sm"
                  variant="primary"
                  onClick={() => void applyMerge()}
                  disabled={
                    mergeBusy || busy || donorBusy || !preview
                    || !isMergePreviewCurrent(preview, currentMergeKey)
                  }
                  title={
                    preview && isMergePreviewCurrent(preview, currentMergeKey)
                      ? "Write the previewed immutable revision"
                      : "Preview the current inputs before applying"
                  }
                >
                  <Check className="h-3.5 w-3.5" /> Apply merge
                </Button>
              </div>

              {mergeError ? (
                <p role="alert" className="border border-danger/40 bg-danger/5 px-2 py-1 text-[10px] text-danger">
                  {mergeError}
                </p>
              ) : null}
              {mergeNotice ? (
                <p role="status" className="border border-verified/40 bg-verified/10 px-2 py-1 text-[10px] text-ink">
                  {mergeNotice}
                </p>
              ) : null}

              {preview ? (
                <div className="space-y-1.5 border border-rule bg-surface/40 p-2">
                  <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                    <span className="border border-ink px-1 text-[9px] uppercase text-ink">Preview only</span>
                    <span className="text-muted">nothing written</span>
                    <span className="ml-auto font-mono text-[10px] text-ink">
                      {revisionLabel(preview.result.revision)}
                    </span>
                  </div>
                  {previewStale ? (
                    <p role="alert" className="border border-warn/50 bg-warn/5 px-2 py-1 text-[10px] text-warn">
                      Inputs changed since this preview, or the current selection is invalid. Run Preview merge again
                      before applying; the draft was not changed.
                    </p>
                  ) : null}
                  <div className="text-[10px] text-muted">
                    {preview.result.item_count} item(s) ·{" "}
                    {preview.result.would_create_revision === false
                      ? "existing revision reused"
                      : "new immutable revision"} ·{" "}
                    {preview.result.sources.map((entry) => (
                      `turns ${entry.indices.join(",")} at ${entry.at} from ${revisionLabel(entry.revision)}`
                    )).join("; ")}
                  </div>
                  <div className="text-[10px] text-muted">
                    Parents: {preview.result.lineage.parents.map((parent) => `${parent.kind}:${parent.id}`).join(" · ") || "none"}
                  </div>
                  <p className="font-mono text-[9px] text-muted">diff {diffSummary(preview.result.diff)}</p>
                  <StudioDiffView
                    left={preview.result.diff.left}
                    right={preview.result.diff.right}
                    changes={preview.result.diff.changes}
                    stale={previewStale}
                  />
                </div>
              ) : null}

              {mergeResult ? (
                <div className="space-y-1.5 border border-rule bg-card p-2">
                  <div className="flex flex-wrap items-center gap-1.5 text-[10px]">
                    <span className="border border-verified/60 px-1 text-[9px] uppercase text-verified">
                      Applied
                    </span>
                    <span className="min-w-0 break-all font-mono text-[10px] text-ink">
                      {revisionLabel(mergeResult.revision)}
                    </span>
                    <span className="text-muted">
                      {mergeResult.created ? "new revision" : "existing revision reused"} · {mergeResult.item_count} item(s)
                    </span>
                  </div>
                  <div className="text-[10px] text-muted">
                    Base {revisionLabel(mergeResult.base.revision)}
                    {mergeResult.base.revision !== draftRevision
                      ? ` (applied against an earlier draft revision; current draft is ${revisionLabel(draftRevision)})`
                      : ""}
                    {" · "}Parents:{" "}
                    {mergeResult.lineage.parents.map((parent) => `${parent.kind}:${parent.id}`).join(" · ") || "none"}
                  </div>
                  <StudioDiffView
                    left={mergeResult.diff.left}
                    right={mergeResult.diff.right}
                    changes={mergeResult.diff.changes}
                  />
                  <div className="flex flex-wrap items-center gap-1 border-t border-rule pt-1.5">
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => {
                        onOpenRevisionResult(mergeResult.revision, mergeResult.items);
                        setMergeNotice(
                          `Opened revision ${revisionLabel(mergeResult.revision)} in the ${active} draft as an unsaved working revision.`,
                        );
                      }}
                      disabled={busy || mergeBusy}
                      title="Replace the active draft with this merged revision; no saved view moves"
                    >
                      <Eye className="h-3.5 w-3.5" /> Open result
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => onRequestForkRevision(mergeResult.revision, mergeResult.items.length)}
                      disabled={busy || mergeBusy}
                      title="Create a local archive branch from this revision using the workbench confirmation"
                    >
                      <GitFork className="h-3.5 w-3.5" /> Create local branch
                    </Button>
                  </div>

                  <div className="border-t border-rule pt-1.5">
                    <div className="text-[10px] font-medium">Save result as a named version</div>
                    <form
                      className="mt-1 flex flex-wrap items-end gap-1"
                      onSubmit={(event) => {
                        event.preventDefault();
                        requestSaveResultVersion();
                      }}
                    >
                      <Input
                        value={versionName}
                        onChange={(event) => setVersionName(event.target.value)}
                        placeholder={draftName || "Version name"}
                        aria-label="Named version for merged result"
                        maxLength={256}
                        className="h-7 min-w-0 flex-1"
                        disabled={saveBusy}
                      />
                      <Button
                        type="submit"
                        size="sm"
                        variant="outline"
                        disabled={saveBusy || !versionName.trim() || busy}
                      >
                        {saveBusy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Save className="h-3.5 w-3.5" />}
                        Save version
                      </Button>
                    </form>
                    <p className="mt-1 text-[10px] text-muted">
                      Checks the current saved head first and uses compare-and-swap; a conflict keeps the draft and this
                      result intact.
                    </p>
                    {saveConfirm ? (
                      <div
                        role="alertdialog"
                        aria-label="Confirm replacing saved view head"
                        className="mt-1 space-y-1 border border-warn/50 bg-warn/5 p-2 text-[10px] text-warn"
                      >
                        <p>
                          Saved view &ldquo;{saveConfirm.name}&rdquo; is at {revisionLabel(saveConfirm.head)}. Saving
                          this result moves that named head to {revisionLabel(mergeResult.revision)}. The previous
                          revision stays addressable in history; the draft is unchanged.
                        </p>
                        <div className="flex flex-wrap items-center gap-1">
                          <Button
                            size="sm"
                            variant="primary"
                            onClick={() => void saveResultVersion(saveConfirm.name, saveConfirm.head)}
                            disabled={saveBusy}
                          >
                            Replace saved head
                          </Button>
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() => setSaveConfirm(null)}
                            disabled={saveBusy}
                          >
                            Cancel
                          </Button>
                        </div>
                      </div>
                    ) : null}
                    {saveError ? (
                      <p role="alert" className="mt-1 break-words text-[10px] text-danger">{saveError}</p>
                    ) : null}
                    {saveMessage ? (
                      <p role="status" className="mt-1 break-words text-[10px] text-verified">{saveMessage}</p>
                    ) : null}
                  </div>
                </div>
              ) : null}
            </div>
          </section>
        </div>

        {/* ------------------------------------------------------------ */}
        {/* Workspace checkpoints                                        */}
        {/* ------------------------------------------------------------ */}
        <section
          id="studio-workspace-panel"
          className="border border-rule"
          aria-label="Workspace checkpoint links"
        >
          <div className="flex flex-wrap items-center gap-2 border-b border-rule px-3 py-2">
            <FolderGit2 className="h-3.5 w-3.5 text-muted" />
            <h3 className="text-[11px] font-semibold">Workspace checkpoints</h3>
            <span className="font-mono text-[9px] text-muted">
              {workspaceLinks === null ? "not loaded" : `${workspaceCount} link(s)`} ·{" "}
              {workspaceScope === "all" ? "all links" : "filtered by target"}
            </span>
            <span className="ml-auto flex flex-wrap items-center gap-1">
              <Button
                size="sm"
                variant="outline"
                onClick={() => void loadWorkspaceState("all")}
                disabled={workspaceBusy}
              >
                {workspaceBusy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <RefreshCw className="h-3.5 w-3.5" />}
                List all
              </Button>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void loadWorkspaceState("target")}
                disabled={workspaceBusy}
              >
                List for target
              </Button>
            </span>
          </div>
          <div className="space-y-2 p-3">
            <p className="text-[10px] text-muted">
              Link, view, and unlink existing workspace checkpoints only. Web restore is disabled and no files or
              repositories are written. Repository paths are never sent to the browser.
            </p>
            <div className="flex flex-wrap items-center gap-1 border border-rule px-2 py-1.5 text-[10px]">
              <span className="text-muted">Target</span>
              <span className="break-words text-ink">{selectorLabel(effectiveWorkspaceTarget)}</span>
              <code className="break-all font-mono text-[9px] text-muted">{effectiveWorkspaceTarget}</code>
              {workspaceTarget ? (
                <Button
                  size="sm"
                  variant="ghost"
                  className="ml-auto"
                  onClick={() => {
                    chooseWorkspaceTarget(null);
                    void loadWorkspaceState("target", `revision:${draftRevision}`);
                  }}
                  disabled={workspaceBusy}
                >
                  Use active draft revision
                </Button>
              ) : (
                <span className="ml-auto text-[9px] text-muted">active {active} draft</span>
              )}
            </div>

            <form
              className="flex flex-wrap items-end gap-1"
              onSubmit={(event) => {
                event.preventDefault();
                void linkCheckpoint();
              }}
            >
              <label className="min-w-0 flex-1 text-[10px] text-muted">
                Workspace checkpoint id
                <Input
                  value={checkpointInput}
                  onChange={(event) => setCheckpointInput(event.target.value)}
                  placeholder="Paste an existing workspace checkpoint id"
                  aria-label="Workspace checkpoint id"
                  maxLength={256}
                  className="mt-0.5 h-7 font-mono text-[11px]"
                  disabled={workspaceBusy}
                />
              </label>
              <Button
                type="submit"
                size="sm"
                variant="outline"
                disabled={workspaceBusy || busy || !checkpointInput.trim()}
                title="Link an existing workspace checkpoint to the target above"
              >
                <Link2 className="h-3.5 w-3.5" /> Link checkpoint
              </Button>
            </form>

            {workspaceError ? (
              <p role="alert" className="border border-danger/40 bg-danger/5 px-2 py-1 text-[10px] text-danger">
                {workspaceError}
              </p>
            ) : null}
            {workspaceNotice ? (
              <p role="status" className="border border-verified/40 bg-verified/10 px-2 py-1 text-[10px] text-ink">
                {workspaceNotice}
              </p>
            ) : null}

            {workspaceLinks === null ? (
              <p className="text-[10px] text-muted">
                {workspaceBusy ? "Loading workspace checkpoint links…" : "Choose List all or List for target to view links."}
              </p>
            ) : workspaceLinks.length === 0 ? (
              <div className="border border-dashed border-rule px-3 py-3 text-[10px] text-muted">
                No workspace checkpoint links were returned for this view. Link an existing checkpoint above or switch
                to List all; restore remains unavailable here.
              </div>
            ) : (
              <ul className="divide-y divide-rule border border-rule">
                {workspaceLinks.map((link, index) => {
                  const linkSelector = workspaceSelectorForLink(link);
                  return (
                    <li key={`${link.checkpoint}-${link.target.kind}-${link.target.id}-${index}`} className="px-2 py-1.5">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <code className="min-w-0 break-all font-mono text-[10px] text-ink">{link.checkpoint}</code>
                        {link.label ? <span className="text-[10px] text-ink">{link.label}</span> : null}
                        <span className="border border-rule px-1 text-[9px] uppercase text-muted">{link.source}</span>
                        <Button
                          size="sm"
                          variant="outline"
                          className="ml-auto"
                          onClick={() => void unlinkCheckpoint(link)}
                          disabled={workspaceBusy || busy || !linkSelector}
                          title={
                            linkSelector
                              ? "Remove this checkpoint association; no files are touched"
                              : "Unsupported link target"
                          }
                        >
                          <Unlink className="h-3.5 w-3.5" /> Unlink
                        </Button>
                      </div>
                      <div className="mt-0.5 break-all font-mono text-[9px] text-muted">
                        target {link.target.kind}:{link.target.id}
                        {" · "}revision {revisionLabel(link.revision)}
                        {link.branch ? ` · git ${link.branch}` : ""}
                        {link.head ? ` · head ${link.head.slice(0, 12)}` : ""}
                        {link.created_at ? ` · ${link.created_at}` : ""}
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
            {workspaceBusy ? (
              <p className="flex items-center gap-1.5 text-[10px] text-muted">
                <Loader2 className="h-3 w-3 animate-spin" /> Updating workspace checkpoint links…
              </p>
            ) : null}
            <p className="text-[10px] text-muted">
              <Info className="mr-1 inline h-3 w-3" />
              Associations are local metadata between a Studio version or branch and an existing workspace checkpoint.
              The web console never restores or writes workspace files.
            </p>
          </div>
        </section>
      </div>
    </section>
  );
}
