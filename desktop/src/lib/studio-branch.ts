/**
 * Shared branch-management contracts and framework-free helpers for the local
 * Studio workbench.
 *
 * The daemon owns lineage, compare, merge and workspace-link semantics. The
 * local route validates and projects every request/response; these helpers only
 * shape immutable revision selectors, graph layout/windowing, keyboard intent
 * and stale-preview checks so they can be tested without a browser.
 */
import { revisionLabel, type StudioDiffChange, type StudioItem } from "./studio";

export type StudioBranchSourceRef = {
  source: string;
  revision: string;
  items: number;
};

export type StudioBranchWorkspaceRef = {
  checkpoint: string;
  label: string | null;
  target_kind: string;
  target_id: string;
  revision?: string | null;
  source: string;
  created_at?: string | null;
};

export type StudioBranchNode = {
  id: string;
  kind: string;
  canonical_id?: string;
  revision?: string;
  snapshot_revision?: string;
  available?: boolean;
  item_count?: number;
  local_only?: boolean;
  sources?: StudioBranchSourceRef[];
  views?: string[];
  checkpoints?: string[];
  workspace_checkpoints?: StudioBranchWorkspaceRef[];
  parents: string[];
  children: string[];
};

export type StudioBranchDiffCounts = {
  changed: number;
  added: number;
  removed: number;
  unchanged: number;
};

export type StudioBranchDiff = StudioBranchDiffCounts & {
  left?: string;
  right?: string;
  changes?: StudioDiffChange[];
};

export type StudioBranchEdge = {
  from: string;
  to: string;
  relation: string;
  parent_revision?: string;
  provenance?: unknown;
  diff: StudioBranchDiff | null;
};

export type StudioBranchCycle = {
  nodes: string[];
  edges: { from: string; to: string; relation: string }[];
};

export type StudioBranchDuplicate = {
  from: string;
  to: string;
  relation: string;
  parent_revision?: string | null;
  count: number;
};

export type StudioBranchGraph = {
  nodes: StudioBranchNode[];
  edges: StudioBranchEdge[];
  cycles: StudioBranchCycle[];
  duplicates: StudioBranchDuplicate[];
  warnings: string[];
  node_count: number;
  edge_count: number;
  focus?: string;
};

export type StudioResolvedSelector = {
  selector: string;
  resolved_as: string;
  node: string;
  kind: string;
  canonical_id: string | null;
  branch: string | null;
  revision: string | null;
};

export type StudioBranchCompareRelationship =
  | "same"
  | "left_is_ancestor"
  | "right_is_ancestor"
  | "diverged"
  | "unrelated";

export type StudioBranchCompareDiff = StudioBranchDiffCounts & {
  left: string;
  right: string;
  changes: StudioDiffChange[];
};

export type StudioBranchCompare = {
  left: StudioResolvedSelector;
  right: StudioResolvedSelector;
  relationship: StudioBranchCompareRelationship;
  first_fork_point: string | null;
  first_fork_points: string[];
  common_ancestors: string[];
  left_upstream: string[];
  right_upstream: string[];
  left_revision: string | null;
  right_revision: string | null;
  common_sources: {
    source: string;
    left_snapshots: string[];
    right_snapshots: string[];
    snapshots_match: boolean;
  }[];
  source_changed: boolean;
  diff: StudioBranchCompareDiff | null;
  cycles: StudioBranchCycle[];
  duplicates: StudioBranchDuplicate[];
  warnings: string[];
};

export type StudioBranchMergeHead = {
  name: string;
  expected: string | null;
  previous: string | null;
  revision: string;
  moved: boolean;
  would_move?: boolean;
  applied: boolean;
};

export type StudioBranchMergeSourceSummary = {
  source: string;
  revision: string;
  index: number;
  kind: string;
  record_ref: string | null;
};

export type StudioBranchMergeSource = {
  selector: string;
  resolved_as: string;
  revision: string;
  branch: string | null;
  indices: number[];
  at: number;
  count: number;
  items: StudioBranchMergeSourceSummary[];
};

export type StudioBranchMergeLineage = {
  parents: {
    kind: string;
    id: string;
    revision: string;
    relation: string;
    provenance: unknown;
  }[];
  sources: StudioBranchSourceRef[];
  recorded: boolean;
};

export type StudioBranchMerge = {
  preview: boolean;
  applied: boolean;
  created: boolean;
  revision: string;
  revision_preexisting: boolean;
  would_create_revision?: boolean;
  item_count: number;
  items: StudioItem[];
  base: {
    selector: string;
    resolved_as: string;
    revision: string;
    branch: string | null;
  };
  sources: StudioBranchMergeSource[];
  lineage: StudioBranchMergeLineage;
  head: StudioBranchMergeHead | null;
  diff: StudioBranchCompareDiff;
};

export type StudioBranchWorkspaceTarget = {
  kind: string;
  id: string;
  revision?: string | null;
};

export type StudioBranchWorkspaceLink = {
  checkpoint: string;
  target: { kind: string; id: string };
  revision: string | null;
  label: string | null;
  head: string | null;
  branch: string | null;
  created_at: string | null;
  source: string;
};

export type StudioBranchWorkspaceList = {
  links: StudioBranchWorkspaceLink[];
  count: number;
};

export type StudioBranchWorkspaceLinkResult = {
  linked: boolean;
  created: boolean;
  target: StudioBranchWorkspaceTarget;
  checkpoint: string;
  checkpoint_revision: string | null;
};

export type StudioBranchWorkspaceUnlinkResult = {
  unlinked: boolean;
  target: StudioBranchWorkspaceTarget;
  checkpoint: string;
  removed: number;
  explicit_removed: number;
  implicit_removed: number;
};

export type StudioBranchGraphRequest = {
  op: "branch_graph";
  branch?: string;
  revision?: string;
};

export type StudioBranchCompareRequest = {
  op: "branch_compare";
  left: string;
  right: string;
};

export type StudioBranchMergeSourceRequest = {
  revision: string;
  indices: number[];
  at?: number;
};

export type StudioBranchMergeRequest = {
  op: "branch_merge";
  base: string;
  sources: StudioBranchMergeSourceRequest[];
  preview: boolean;
  preview_revision?: string;
};

export type StudioBranchWorkspaceRequest =
  | {
    op: "branch_workspace";
    action: "link" | "unlink";
    checkpoint: string;
    target: string;
  }
  | {
    op: "branch_workspace";
    action: "list";
    checkpoint?: string;
    target?: string;
  };

export type StudioBranchRequest =
  | StudioBranchGraphRequest
  | StudioBranchCompareRequest
  | StudioBranchMergeRequest
  | StudioBranchWorkspaceRequest;

export const BRANCH_GRAPH_NODE_LIMIT = 80;
export const BRANCH_GRAPH_EDGE_LIMIT = 160;

const REVISION_HASH = /^[0-9a-f]{64}$/;

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function isRevisionHash(value: string): boolean {
  return REVISION_HASH.test(value);
}

export function revisionSelector(revision: string): string {
  return `revision:${revision}`;
}

export function branchSelector(branch: string): string {
  return `branch:${branch}`;
}

/** Immutable compare/workspace target selector for a branch or revision node. */
export function versionSelectorForNode(node: StudioBranchNode): string | null {
  if (node.kind === "branch") {
    const branch = node.canonical_id ?? node.id.replace(/^branch:/, "");
    return branch ? branchSelector(branch) : null;
  }
  if (node.kind === "revision" && node.revision) {
    return revisionSelector(node.revision);
  }
  return null;
}

/** Graph focus field for a node: branch nodes focus by id, revision nodes by hash. */
export function graphFocusForNode(
  node: StudioBranchNode,
): { branch: string } | { revision: string } | null {
  if (node.kind === "branch") {
    const branch = node.canonical_id ?? node.id.replace(/^branch:/, "");
    return branch ? { branch } : null;
  }
  if (node.kind === "revision" && node.revision) {
    return { revision: node.revision };
  }
  return null;
}

export function branchNodeTitle(node: StudioBranchNode): string {
  if (node.kind === "revision") {
    const revision = node.revision ?? node.id.replace(/^revision:/, "");
    const short = `revision ${revisionLabel(revision)}`;
    const views = node.views ?? [];
    return views.length > 0 ? `${short} · view ${views.join(", ")}` : short;
  }
  if (node.kind === "branch") {
    const branch = node.canonical_id ?? node.id.replace(/^branch:/, "");
    return `branch ${branch}`;
  }
  if (node.kind === "source") {
    const source = node.canonical_id ?? node.id;
    const snapshot = node.snapshot_revision ? ` @ ${revisionLabel(node.snapshot_revision)}` : "";
    return `source ${source}${snapshot}`;
  }
  if (node.kind === "session") {
    return `session ${node.canonical_id ?? node.id.replace(/^session:/, "")}`;
  }
  return `${node.kind} ${node.id}`;
}

export function describeSelector(
  selector: string,
  nodes: readonly StudioBranchNode[],
): string {
  if (selector.startsWith("revision:")) {
    const hash = selector.slice("revision:".length);
    const node = nodes.find((entry) => entry.kind === "revision" && entry.revision === hash);
    return node ? branchNodeTitle(node) : `revision ${revisionLabel(hash)}`;
  }
  if (selector.startsWith("branch:")) {
    const id = selector.slice("branch:".length);
    const node = nodes.find(
      (entry) => entry.kind === "branch" && (entry.canonical_id ?? entry.id.slice("branch:".length)) === id,
    );
    return node ? branchNodeTitle(node) : `branch ${id}`;
  }
  return selector;
}

export function diffSummary(diff: StudioBranchDiff | null | undefined): string {
  if (!diff) return "no diff";
  const parts: string[] = [];
  if (diff.added) parts.push(`+${diff.added}`);
  if (diff.removed) parts.push(`-${diff.removed}`);
  if (diff.changed) parts.push(`~${diff.changed}`);
  if (diff.unchanged) parts.push(`=${diff.unchanged}`);
  return parts.length > 0 ? parts.join(" ") : "no changes";
}

export function edgeProvenanceLabel(provenance: unknown): string | null {
  if (typeof provenance === "string") return provenance;
  if (!isRecord(provenance)) return null;
  if (Array.isArray(provenance.uses)) {
    const roles = provenance.uses
      .map((use) => (isRecord(use) && typeof use.role === "string" ? use.role : null))
      .filter((role): role is string => role !== null);
    return roles.length > 0
      ? `parents: ${roles.join(", ")}`
      : `${provenance.uses.length} parent use(s)`;
  }
  if (typeof provenance.items === "number") {
    return `${provenance.items} source item(s)`;
  }
  if (typeof provenance.role === "string") {
    if (provenance.role === "fork") {
      if (typeof provenance.revision === "string") {
        return `fork of ${revisionLabel(provenance.revision)}`;
      }
      if (typeof provenance.source === "string") return `fork source ${provenance.source}`;
    }
    return provenance.role;
  }
  if (typeof provenance.source === "string") return `from ${provenance.source}`;
  return null;
}

export function branchEdgeSummary(
  edge: StudioBranchEdge,
  resolveLabel: (id: string) => string,
): string {
  const provenance = edgeProvenanceLabel(edge.provenance);
  const diff = edge.diff ? ` · diff ${diffSummary(edge.diff)}` : "";
  const extra = provenance ? ` · ${provenance}` : "";
  return `${resolveLabel(edge.from)} → ${resolveLabel(edge.to)} · ${edge.relation}${extra}${diff}`;
}

export type BranchGraphLayout = {
  nodes: StudioBranchNode[];
  edges: StudioBranchEdge[];
  depthById: Record<string, number>;
  totalNodes: number;
  totalEdges: number;
  hiddenNodes: number;
  hiddenEdges: number;
  truncated: boolean;
};

/**
 * Lay a possibly multi-parent DAG out by longest-parent depth, then window it
 * so a large graph never renders unbounded nodes or edges. Cycles are handled
 * by processing only resolved parents; unresolved nodes keep depth 0.
 */
export function layoutBranchGraph(
  graph: StudioBranchGraph,
  limits: { maxNodes?: number; maxEdges?: number } = {},
): BranchGraphLayout {
  const maxNodes = limits.maxNodes ?? BRANCH_GRAPH_NODE_LIMIT;
  const maxEdges = limits.maxEdges ?? BRANCH_GRAPH_EDGE_LIMIT;
  const ids = new Set(graph.nodes.map((node) => node.id));
  const remainingParents = new Map<string, Set<string>>();
  const children = new Map<string, Set<string>>();
  for (const id of ids) {
    remainingParents.set(id, new Set());
    children.set(id, new Set());
  }
  for (const edge of graph.edges) {
    if (!ids.has(edge.from) || !ids.has(edge.to) || edge.from === edge.to) continue;
    remainingParents.get(edge.to)?.add(edge.from);
    children.get(edge.from)?.add(edge.to);
  }
  const depth = new Map<string, number>();
  for (const id of ids) depth.set(id, 0);
  const queue = [...ids].filter((id) => remainingParents.get(id)?.size === 0).sort();
  let cursor = 0;
  while (cursor < queue.length) {
    const id = queue[cursor];
    cursor += 1;
    const base = depth.get(id) ?? 0;
    for (const child of children.get(id) ?? []) {
      depth.set(child, Math.max(depth.get(child) ?? 0, base + 1));
      const pending = remainingParents.get(child);
      pending?.delete(id);
      if (pending && pending.size === 0) queue.push(child);
    }
  }
  const sorted = [...graph.nodes].sort((left, right) => {
    const delta = (depth.get(left.id) ?? 0) - (depth.get(right.id) ?? 0);
    if (delta !== 0) return delta;
    return left.id < right.id ? -1 : left.id > right.id ? 1 : 0;
  });
  const nodeLimit = Math.max(0, Math.floor(maxNodes));
  const edgeLimit = Math.max(0, Math.floor(maxEdges));
  const nodes = sorted.slice(0, nodeLimit);
  const visible = new Set(nodes.map((node) => node.id));
  const edges = graph.edges
    .filter((edge) => visible.has(edge.from) && visible.has(edge.to) && edge.from !== edge.to)
    .slice(0, edgeLimit);
  const depthById: Record<string, number> = {};
  for (const node of sorted) {
    depthById[node.id] = depth.get(node.id) ?? 0;
  }
  const totalNodes = graph.nodes.length;
  const totalEdges = graph.edges.length;
  return {
    nodes,
    edges,
    depthById,
    totalNodes,
    totalEdges,
    hiddenNodes: totalNodes - nodes.length,
    hiddenEdges: totalEdges - edges.length,
    truncated: totalNodes > nodes.length || totalEdges > edges.length,
  };
}

export type BranchGraphKeyIntent =
  | { type: "focus"; index: number }
  | { type: "select"; index: number }
  | { type: "clear" };

export function graphKeyIntent(input: {
  key: string;
  shiftKey?: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  count: number;
  focus: number;
}): BranchGraphKeyIntent | null {
  const { key, count, focus } = input;
  if (input.ctrlKey || input.metaKey || input.altKey) return null;
  if (key === "Escape") return { type: "clear" };
  if (!Number.isSafeInteger(count) || count <= 0) return null;
  const current = Number.isSafeInteger(focus) && focus >= 0 && focus < count ? focus : -1;
  if (key === "ArrowDown" || key === "j") {
    return { type: "focus", index: current < 0 ? 0 : Math.min(count - 1, current + 1) };
  }
  if (key === "ArrowUp" || key === "k") {
    return { type: "focus", index: current < 0 ? 0 : Math.max(0, current - 1) };
  }
  if (key === "Home") return { type: "focus", index: 0 };
  if (key === "End") return { type: "focus", index: count - 1 };
  if (key === "Enter" || key === " ") {
    return current < 0 ? { type: "focus", index: 0 } : { type: "select", index: current };
  }
  return null;
}

export const BRANCH_RELATIONSHIP_LABELS: Record<string, string> = {
  same: "Same node or revision",
  left_is_ancestor: "Left is an ancestor of right",
  right_is_ancestor: "Right is an ancestor of left",
  diverged: "Diverged from a common ancestor",
  unrelated: "No common ancestor",
};

export function relationshipLabel(value: string): string {
  return BRANCH_RELATIONSHIP_LABELS[value] ?? value;
}

export function compareForkPoints(compare: StudioBranchCompare): string[] {
  if (compare.first_fork_point) return [compare.first_fork_point];
  return compare.first_fork_points;
}

export function compareForkSummary(compare: StudioBranchCompare): string {
  const points = compareForkPoints(compare);
  if (points.length === 0) return "No common ancestor or fork point.";
  if (points.length === 1) return `First fork point: ${points[0]}`;
  return `Multiple fork points (no single first fork point): ${points.join(", ")}`;
}

export function compareSourceChanges(compare: StudioBranchCompare) {
  return compare.common_sources.filter((entry) => !entry.snapshots_match);
}

export type MergeSelectionInput = {
  baseRevision: string;
  donorRevision: string;
  baseItemCount: number;
  donorItemCount: number;
  selected: readonly number[];
  at: number;
};

export type MergeSelectionResult =
  | {
    ok: true;
    baseRevision: string;
    donorRevision: string;
    indices: number[];
    at: number;
    key: string;
  }
  | { ok: false; error: string };

export const MAX_MERGE_INDICES = 10_000;

export function mergeSnapshotKey(input: {
  baseRevision: string;
  donorRevision: string;
  indices: readonly number[];
  at: number;
}): string {
  const indices = [...new Set(input.indices)].sort((left, right) => left - right);
  return `${input.baseRevision}|${input.donorRevision}|${indices.join(",")}|${input.at}`;
}

export function validateMergeSelection(input: MergeSelectionInput): MergeSelectionResult {
  if (!isRevisionHash(input.baseRevision)) {
    return { ok: false, error: "The active draft has no immutable base revision." };
  }
  if (!isRevisionHash(input.donorRevision)) {
    return { ok: false, error: "Choose a donor branch or revision first." };
  }
  if (!Number.isSafeInteger(input.donorItemCount) || input.donorItemCount < 1) {
    return { ok: false, error: "The donor revision has no turns to merge." };
  }
  if (!Number.isSafeInteger(input.baseItemCount) || input.baseItemCount < 0) {
    return { ok: false, error: "The active draft item count is invalid." };
  }
  if (input.selected.length === 0) {
    return { ok: false, error: "Select at least one donor turn to merge." };
  }
  if (input.selected.length > MAX_MERGE_INDICES) {
    return { ok: false, error: `Select at most ${MAX_MERGE_INDICES} donor turns.` };
  }
  const seen = new Set<number>();
  const indices: number[] = [];
  for (const raw of input.selected) {
    if (!Number.isSafeInteger(raw) || raw < 1 || raw > input.donorItemCount) {
      return {
        ok: false,
        error: `Donor turn ${String(raw)} is outside 1..${input.donorItemCount}.`,
      };
    }
    if (seen.has(raw)) {
      return { ok: false, error: `Donor turn ${raw} is selected more than once.` };
    }
    seen.add(raw);
    indices.push(raw);
  }
  indices.sort((left, right) => left - right);
  if (!Number.isSafeInteger(input.at) || input.at < 1 || input.at > input.baseItemCount + 1) {
    return {
      ok: false,
      error: `Insertion position must be between 1 and ${input.baseItemCount + 1} (1 = before the first base item, ${input.baseItemCount + 1} = append).`,
    };
  }
  return {
    ok: true,
    baseRevision: input.baseRevision,
    donorRevision: input.donorRevision,
    indices,
    at: input.at,
    key: mergeSnapshotKey({
      baseRevision: input.baseRevision,
      donorRevision: input.donorRevision,
      indices,
      at: input.at,
    }),
  };
}

export function parseInsertPosition(value: string, baseItemCount: number): number | null {
  const trimmed = value.trim();
  if (!/^[0-9]+$/.test(trimmed)) return null;
  const parsed = Number(trimmed);
  if (!Number.isSafeInteger(parsed) || parsed < 1 || parsed > baseItemCount + 1) return null;
  return parsed;
}

export function describeInsertPosition(at: number | null, baseItemCount: number): string {
  if (at === null) {
    return `Enter a position between 1 and ${baseItemCount + 1}.`;
  }
  if (at === baseItemCount + 1) {
    return `Position ${at} appends after the last base item.`;
  }
  if (at === 1) {
    return "Position 1 inserts before the first base item.";
  }
  return `Position ${at} inserts before base item ${at}.`;
}

export function isMergePreviewCurrent(
  preview: { key: string } | null | undefined,
  currentKey: string | null,
): boolean {
  return Boolean(preview && currentKey !== null && preview.key === currentKey);
}

export function validateVersionName(
  value: string,
): { ok: true; name: string } | { ok: false; error: string } {
  const name = value.trim();
  if (!name) return { ok: false, error: "Name the version before saving." };
  if (name.length > 256) {
    return { ok: false, error: "Version name must be at most 256 characters." };
  }
  if (/[\u0000-\u001f\u007f]/.test(name)) {
    return { ok: false, error: "Version name contains control characters." };
  }
  return { ok: true, name };
}

export function workspaceSelectorForLink(link: {
  target: { kind: string; id: string };
}): string | null {
  if (link.target.kind === "branch" && link.target.id) return branchSelector(link.target.id);
  if (link.target.kind === "revision" && link.target.id) return revisionSelector(link.target.id);
  return null;
}
