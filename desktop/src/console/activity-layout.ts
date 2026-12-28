import type { Activity } from "../lib/attention";

/** Layout defaults tuned for the 290px right-hand activity rail. */
export const ACTIVITY_GRAPH_DEFAULT_WIDTH = 290;
export const ACTIVITY_ROW_HEIGHT = 48;
export const ACTIVITY_COMPACT_ROW_HEIGHT = 28;
export const LANE_WIDTH = 16;
export const LANE_PADDING = 8;
export const COMPACT_INDENT_STEP = 8;
export const COMPACT_INDENT_PADDING = 8;
export const MAX_VISIBLE_LANES = 4;
export const MAX_TREE_INDENT = 4;

export type ActivityLayoutMode = "graph" | "tree";

export type ActivityKind =
  | "agent"
  | "subagent"
  | "terminal"
  | "tool"
  | "check"
  | "other";

export type ActivityState =
  | "running"
  | "waiting"
  | "completed"
  | "failed"
  | "cancelled"
  | "unknown";

export type ActivityStateTone = "verified" | "warn" | "danger" | "muted";

export type ActivityEdgeRole =
  | "fork"
  | "return"
  | "wait"
  | "reference"
  | "parent"
  | "other";

export type ActivityLayoutOptions = {
  /** Last painted lanes, scoped to the mounted graph. */
  previousLanes?: ReadonlyMap<string, number>;
  /** Compact tree presentation instead of the default git lane graph. */
  compact?: boolean;
  /** Available rail width in points; defaults to 290. */
  width?: number;
  /** Explicit lane clamp override (at least 1). */
  maxLanes?: number;
  /** Explicit compact-tree indent clamp override (at least 0). */
  maxIndent?: number;
};

export type ActivityGraphRow = {
  activity: Activity;
  id: string;
  /** Row index in this layout's display order. */
  row: number;
  /** Chronological index after seq ordering and id de-duplication. */
  order: number;
  seq: number;
  kind: ActivityKind;
  state: ActivityState;
  /** Raw git lane and the lane clamped into the visible gutter. */
  lane: number;
  visibleLane: number;
  laneClamped: boolean;
  /** Raw tree depth and the indent clamped into the visible gutter. */
  depth: number;
  indent: number;
  indentClamped: boolean;
  /** Column in the active mode (visibleLane in graph, indent in compact tree). */
  column: number;
  /** Effective structural parent after missing-parent and cycle handling. */
  parent: string | null;
  missingParent: boolean;
  cycleBroken: boolean;
  hasChildren: boolean;
  hasLaterSibling: boolean;
  /** Vertical connector segments, in visible gutter columns. */
  through: number[];
  top: number[];
  bottom: number[];
  /** Compact tree: parent column for the horizontal elbow, null when none. */
  elbowFrom: number | null;
};

export type ActivityGraphEdge = {
  id: string;
  /** "parent" for the structural link, or the normalized declared edge kind. */
  kind: string;
  rawKind: string;
  /** Graph role used for drawing: fork, return, wait (awaits), reference, parent. */
  role: ActivityEdgeRole;
  from: string;
  to: string;
  fromRow: number;
  toRow: number;
  fromColumn: number;
  toColumn: number;
  direction: "down" | "up" | "same";
  /** Whether the renderer draws a curve/line for this relation. */
  drawn: boolean;
};

export type ActivityGraphLayout = {
  mode: ActivityLayoutMode;
  width: number;
  rows: ActivityGraphRow[];
  edges: ActivityGraphEdge[];
  /** Raw git lane count before width clamping. */
  laneCount: number;
  /** Visible gutter columns in the active mode. */
  columns: number;
  gutterWidth: number;
  rowHeight: number;
  maxDepth: number;
  maxLanes: number;
  maxIndent: number;
  duplicateCount: number;
  /** True when a lane (graph) or depth (compact tree) was clamped. */
  clamped: boolean;
};

export function activityKind(value: unknown): ActivityKind {
  switch (String(value ?? "").trim().toLowerCase()) {
    case "agent":
      return "agent";
    case "subagent":
      return "subagent";
    case "terminal":
      return "terminal";
    case "tool":
      return "tool";
    case "check":
      return "check";
    default:
      return "other";
  }
}

export function activityKindLabel(kind: ActivityKind): string {
  return kind === "other" ? "activity" : kind;
}

export function activityState(value: unknown): ActivityState {
  switch (String(value ?? "").trim().toLowerCase()) {
    case "running":
      return "running";
    case "waiting":
      return "waiting";
    case "completed":
      return "completed";
    case "failed":
      return "failed";
    case "cancelled":
      return "cancelled";
    default:
      return "unknown";
  }
}

export function activityStateLabel(state: ActivityState): string {
  return state;
}

export function activityStateTone(state: ActivityState): ActivityStateTone {
  switch (state) {
    case "running":
      return "verified";
    case "waiting":
      return "warn";
    case "failed":
      return "danger";
    default:
      return "muted";
  }
}

/**
 * Maps declared edge kinds onto graph roles. The daemon writes "awaits",
 * "returns" and "references"; singular aliases and "fork" remain supported.
 */
export function activityEdgeRole(kind: unknown): ActivityEdgeRole {
  switch (String(kind ?? "").trim().toLowerCase()) {
    case "wait":
    case "waits":
    case "await":
    case "awaits":
      return "wait";
    case "return":
    case "returns":
      return "return";
    case "fork":
    case "forks":
      return "fork";
    case "parent":
      return "parent";
    case "reference":
    case "references":
      return "reference";
    default:
      return "other";
  }
}

function sanitizeWidth(width: number | undefined): number {
  return typeof width === "number" && Number.isFinite(width) && width > 0
    ? width
    : ACTIVITY_GRAPH_DEFAULT_WIDTH;
}

/** Maximum visible git lanes that fit a rail of `width` points. */
export function maxLanesForWidth(width: number): number {
  const available = sanitizeWidth(width);
  return Math.max(1, Math.min(MAX_VISIBLE_LANES, Math.floor(available / 64)));
}

/** Maximum compact-tree indent steps that fit a rail of `width` points. */
export function maxIndentForWidth(width: number): number {
  const available = sanitizeWidth(width);
  return Math.max(0, Math.min(MAX_TREE_INDENT, Math.floor((available - 120) / 40)));
}

/** X coordinate of a gutter column's center for the active mode. */
export function activityColumnX(mode: ActivityLayoutMode, column: number): number {
  const safeColumn = Number.isFinite(column) && column > 0 ? Math.floor(column) : 0;
  return mode === "tree"
    ? COMPACT_INDENT_PADDING + safeColumn * COMPACT_INDENT_STEP
    : LANE_PADDING + safeColumn * LANE_WIDTH;
}

type NormalizedActivity = {
  activity: Activity;
  id: string;
  inputIndex: number;
  seq: number;
};

type EdgeDraft = {
  from: number;
  to: number;
  kind: string;
  rawKind: string;
  structural: boolean;
};

type Forest = {
  items: NormalizedActivity[];
  duplicateCount: number;
  idToIndex: Map<string, number>;
  parentIndex: Array<number | null>;
  children: number[][];
  depth: number[];
  missingParent: boolean[];
  cycleBroken: boolean[];
  hasLaterSibling: boolean[];
  declared: EdgeDraft[];
};

function normalizeActivities(activities: readonly Activity[] | null | undefined): {
  items: NormalizedActivity[];
  duplicateCount: number;
} {
  const source = Array.isArray(activities) ? activities : [];
  const candidates: NormalizedActivity[] = [];
  for (let inputIndex = 0; inputIndex < source.length; inputIndex += 1) {
    const activity = source[inputIndex];
    if (!activity || typeof activity !== "object") continue;
    const rawSeq = activity.seq;
    const seq =
      typeof rawSeq === "number" && Number.isFinite(rawSeq)
        ? rawSeq
        : Number.POSITIVE_INFINITY;
    candidates.push({
      activity,
      id: typeof activity.id === "string" ? activity.id : String(activity.id ?? ""),
      inputIndex,
      seq,
    });
  }
  candidates.sort((left, right) => {
    if (left.seq !== right.seq) return left.seq < right.seq ? -1 : 1;
    return left.inputIndex - right.inputIndex;
  });
  const seen = new Set<string>();
  const items: NormalizedActivity[] = [];
  let duplicateCount = 0;
  for (const candidate of candidates) {
    if (seen.has(candidate.id)) {
      duplicateCount += 1;
      continue;
    }
    seen.add(candidate.id);
    items.push(candidate);
  }
  return { items, duplicateCount };
}

function buildForest(activities: readonly Activity[] | null | undefined): Forest {
  const { items, duplicateCount } = normalizeActivities(activities);
  const count = items.length;

  const idToIndex = new Map<string, number>();
  for (let index = 0; index < count; index += 1) {
    const id = items[index].id;
    if (!idToIndex.has(id)) idToIndex.set(id, index);
  }

  const parentIndex: Array<number | null> = new Array(count).fill(null);
  const missingParent: boolean[] = new Array(count).fill(false);
  const cycleBroken: boolean[] = new Array(count).fill(false);
  for (let index = 0; index < count; index += 1) {
    const rawParent = items[index].activity.parent;
    if (typeof rawParent !== "string" || rawParent.trim() === "") continue;
    const parent = idToIndex.get(rawParent);
    if (parent === undefined) {
      missingParent[index] = true;
      continue;
    }
    parentIndex[index] = parent;
  }

  // Break every parent cycle deterministically: the lowest display index in the
  // cycle becomes a root. This keeps the forest acyclic without inventing links.
  const state = new Uint8Array(count);
  for (let start = 0; start < count; start += 1) {
    if (state[start] !== 0) continue;
    const path: number[] = [];
    const position = new Map<number, number>();
    let current: number | null = start;
    while (current !== null) {
      const currentState = state[current];
      if (currentState === 2) break;
      if (currentState === 1) {
        const cycleStart = position.get(current);
        if (cycleStart !== undefined) {
          let breakNode = path[cycleStart];
          for (let k = cycleStart + 1; k < path.length; k += 1) {
            if (path[k] < breakNode) breakNode = path[k];
          }
          parentIndex[breakNode] = null;
          cycleBroken[breakNode] = true;
        }
        break;
      }
      state[current] = 1;
      position.set(current, path.length);
      path.push(current);
      current = parentIndex[current];
    }
    for (const node of path) state[node] = 2;
  }

  const depth: number[] = new Array(count).fill(-1);
  for (let index = 0; index < count; index += 1) {
    if (depth[index] !== -1) continue;
    const chain: number[] = [];
    let current: number | null = index;
    while (current !== null && depth[current] === -1) {
      chain.push(current);
      current = parentIndex[current];
    }
    let nextDepth = current !== null ? depth[current] : -1;
    for (let k = chain.length - 1; k >= 0; k -= 1) {
      nextDepth += 1;
      depth[chain[k]] = nextDepth;
    }
  }

  const children: number[][] = Array.from({ length: count }, () => []);
  for (let index = 0; index < count; index += 1) {
    const parent = parentIndex[index];
    if (parent !== null) children[parent].push(index);
  }
  const hasLaterSibling: boolean[] = new Array(count).fill(false);
  for (const kids of children) {
    for (let k = 0; k < kids.length - 1; k += 1) {
      hasLaterSibling[kids[k]] = true;
    }
  }

  // Only relations declared by `parent` and `edges` are kept. Edges to unknown
  // or self targets are dropped rather than guessed.
  const declared: EdgeDraft[] = [];
  const seenEdges = new Set<string>();
  for (let index = 0; index < count; index += 1) {
    const parent = parentIndex[index];
    if (parent !== null) seenEdges.add(`${parent}|parent|${index}`);
  }
  for (let from = 0; from < count; from += 1) {
    const edges = items[from].activity.edges;
    if (!Array.isArray(edges)) continue;
    for (const edge of edges) {
      if (!edge || typeof edge !== "object") continue;
      const targetId = typeof edge.target === "string" ? edge.target : "";
      if (!targetId) continue;
      const to = idToIndex.get(targetId);
      if (to === undefined || to === from) continue;
      const rawKind = typeof edge.kind === "string" ? edge.kind : "";
      const trimmedKind = rawKind.trim();
      const kind = trimmedKind.toLowerCase() || "other";
      const key = `${from}|${kind}|${to}`;
      if (seenEdges.has(key)) continue;
      seenEdges.add(key);
      declared.push({
        from,
        to,
        kind,
        rawKind: trimmedKind || kind,
        structural: false,
      });
    }
  }

  return {
    items,
    duplicateCount,
    idToIndex,
    parentIndex,
    children,
    depth,
    missingParent,
    cycleBroken,
    hasLaterSibling,
    declared,
  };
}

type GraphGeometry = {
  lane: number[];
  visibleLane: number[];
  laneClamped: boolean[];
  through: number[][];
  top: number[][];
  bottom: number[][];
  laneCount: number;
  visibleLaneCount: number;
};

function allocateLane(pending: Array<string | null>, forbid: number): number {
  for (let index = 0; index < pending.length; index += 1) {
    if (index !== forbid && pending[index] === null) return index;
  }
  pending.push(null);
  return pending.length - 1;
}

/**
 * Use child lookahead for an initial snapshot only. A live graph pins lanes
 * from the previous paint; a late child forks around an occupied old lane.
 */
function computeGraphGeometry(forest: Forest, maxLanes: number, previous?: ReadonlyMap<string, number>): GraphGeometry {
  const count = forest.items.length;
  const lane: number[] = new Array(count).fill(0);
  const visibleLane: number[] = new Array(count).fill(0);
  const laneClamped: boolean[] = new Array(count).fill(false);
  const through: number[][] = Array.from({ length: count }, () => []);
  const top: number[][] = Array.from({ length: count }, () => []);
  const bottom: number[][] = Array.from({ length: count }, () => []);
  if (count === 0) {
    return {
      lane,
      visibleLane,
      laneClamped,
      through,
      top,
      bottom,
      laneCount: 0,
      visibleLaneCount: 0,
    };
  }

  const futureChildren: number[] = new Array(count).fill(0);
  for (let index = 0; index < count; index += 1) {
    for (const child of forest.children[index]) {
      if (child > index) futureChildren[index] += 1;
    }
  }

  const pending: Array<string | null> = [];
  const firstChildTaken = new Set<number>();
  let laneCount = 0;

  for (let index = 0; index < count; index += 1) {
    const before = pending.slice();
    const parent = forest.parentIndex[index];
    let chosen: number;
    let continued = false;
    const prior = previous?.get(forest.items[index].id);
    if (prior !== undefined) {
      chosen = prior;
      while (pending.length <= chosen) pending.push(null);
      continued = parent !== null && parent < index && pending[chosen] === forest.items[parent].id;
      if (!continued) before[chosen] = null;
    } else if (parent !== null && parent < index) {
      const parentLane = lane[parent];
      if (
        !firstChildTaken.has(parent) &&
        pending[parentLane] === forest.items[parent].id
      ) {
        chosen = parentLane;
        continued = true;
      } else {
        chosen = allocateLane(pending, parentLane);
      }
    } else {
      chosen = allocateLane(pending, -1);
    }
    if (continued && parent !== null) firstChildTaken.add(parent);

    lane[index] = chosen;
    if (chosen + 1 > laneCount) laneCount = chosen + 1;
    visibleLane[index] = Math.min(chosen, maxLanes - 1);
    laneClamped[index] = chosen > maxLanes - 1;
    pending[chosen] =
      futureChildren[index] > 0 ? forest.items[index].id : null;

    const topSet = new Set<number>();
    const bottomSet = new Set<number>();
    const throughSet = new Set<number>();
    const length = Math.max(before.length, pending.length);
    for (let raw = 0; raw < length; raw += 1) {
      const had = raw < before.length ? before[raw] : null;
      const has = raw < pending.length ? pending[raw] : null;
      const clamped = Math.min(raw, maxLanes - 1);
      if (raw === chosen) {
        if (had !== null) topSet.add(clamped);
        if (has !== null) bottomSet.add(clamped);
        continue;
      }
      if (had !== null && has !== null) throughSet.add(clamped);
      else if (had !== null) topSet.add(clamped);
      else if (has !== null) bottomSet.add(clamped);
    }
    through[index] = [...throughSet].sort((left, right) => left - right);
    top[index] = [...topSet].sort((left, right) => left - right);
    bottom[index] = [...bottomSet].sort((left, right) => left - right);
  }

  return {
    lane,
    visibleLane,
    laneClamped,
    through,
    top,
    bottom,
    laneCount,
    visibleLaneCount: Math.min(laneCount, maxLanes),
  };
}

type TreeGeometry = {
  order: number[];
  position: number[];
  column: number[];
  through: number[][];
  top: number[][];
  bottom: number[][];
  elbowFrom: Array<number | null>;
  maxDepth: number;
  columnCount: number;
};

/**
 * Compact tree in depth-first pre-order. Indentation is the parent depth,
 * clamped to the rail; ancestors with later siblings keep a vertical guide.
 */
function computeTreeGeometry(forest: Forest, maxIndent: number): TreeGeometry {
  const count = forest.items.length;
  const order: number[] = [];
  const position: number[] = new Array(count).fill(-1);
  const column: number[] = new Array(count).fill(0);
  const through: number[][] = Array.from({ length: count }, () => []);
  const top: number[][] = Array.from({ length: count }, () => []);
  const bottom: number[][] = Array.from({ length: count }, () => []);
  const elbowFrom: Array<number | null> = new Array(count).fill(null);
  if (count === 0) {
    return {
      order,
      position,
      column,
      through,
      top,
      bottom,
      elbowFrom,
      maxDepth: 0,
      columnCount: 0,
    };
  }

  const stack: number[] = [];
  for (let index = count - 1; index >= 0; index -= 1) {
    if (forest.parentIndex[index] === null) stack.push(index);
  }
  while (stack.length > 0) {
    const current = stack.pop();
    if (current === undefined) break;
    order.push(current);
    const kids = forest.children[current];
    for (let k = kids.length - 1; k >= 0; k -= 1) stack.push(kids[k]);
  }
  // The forest is acyclic, so every row is reached; keep this guard for safety.
  if (order.length < count) {
    const reached = new Set(order);
    for (let index = 0; index < count; index += 1) {
      if (!reached.has(index)) order.push(index);
    }
  }

  let maxDepth = 0;
  for (let index = 0; index < count; index += 1) {
    const depth = forest.depth[index];
    if (depth > maxDepth) maxDepth = depth;
    column[index] = Math.min(depth, maxIndent);
  }
  for (let row = 0; row < order.length; row += 1) {
    position[order[row]] = row;
  }

  let columnCount = 1;
  for (const activityIndex of order) {
    const parent = forest.parentIndex[activityIndex];
    const depth = forest.depth[activityIndex];
    const ownColumn = column[activityIndex];
    if (ownColumn + 1 > columnCount) columnCount = ownColumn + 1;

    if (parent === null) {
      elbowFrom[activityIndex] = null;
      top[activityIndex] = [];
      through[activityIndex] = [];
    } else {
      const parentColumn = column[parent];
      elbowFrom[activityIndex] = parentColumn !== ownColumn ? parentColumn : null;
      top[activityIndex] = [parentColumn];
      const guideSet = new Set(through[parent]);
      if (forest.hasLaterSibling[parent] && depth >= 2) {
        guideSet.add(Math.min(depth - 2, maxIndent));
      }
      through[activityIndex] = [...guideSet].sort((left, right) => left - right);
    }

    const bottomSet = new Set<number>();
    if (forest.children[activityIndex].length > 0) bottomSet.add(ownColumn);
    if (parent !== null && forest.hasLaterSibling[activityIndex]) {
      bottomSet.add(column[parent]);
    }
    bottom[activityIndex] = [...bottomSet].sort((left, right) => left - right);
  }

  return {
    order,
    position,
    column,
    through,
    top,
    bottom,
    elbowFrom,
    maxDepth,
    columnCount,
  };
}

function edgeDrafts(forest: Forest): EdgeDraft[] {
  const drafts: EdgeDraft[] = [];
  for (let to = 0; to < forest.items.length; to += 1) {
    const from = forest.parentIndex[to];
    if (from === null) continue;
    drafts.push({ from, to, kind: "parent", rawKind: "parent", structural: true });
  }
  for (const edge of forest.declared) drafts.push(edge);
  return drafts;
}

/**
 * Compute the activity graph layout for a git-lane graph (default) or compact
 * tree, clamped to the rail width. Relations come only from `parent` and
 * `edges`; missing parents become roots, cycles are broken deterministically,
 * duplicate ids keep their earliest seq, and self/unknown edges are dropped.
 */
export function layoutActivities(
  activities: readonly Activity[] | null | undefined,
  options: ActivityLayoutOptions = {},
): ActivityGraphLayout {
  const mode: ActivityLayoutMode = options.compact ? "tree" : "graph";
  const width = sanitizeWidth(options.width);
  const maxLanes =
    typeof options.maxLanes === "number" && Number.isFinite(options.maxLanes)
      ? Math.max(1, Math.floor(options.maxLanes))
      : maxLanesForWidth(width);
  const maxIndent =
    typeof options.maxIndent === "number" && Number.isFinite(options.maxIndent)
      ? Math.max(0, Math.floor(options.maxIndent))
      : maxIndentForWidth(width);

  const forest = buildForest(activities);
  const graph = computeGraphGeometry(forest, maxLanes, options.previousLanes);
  const tree = computeTreeGeometry(forest, maxIndent);
  const count = forest.items.length;
  const order: number[] =
    mode === "tree"
      ? tree.order
      : Array.from({ length: count }, (_, index) => index);

  const rows: ActivityGraphRow[] = order.map((activityIndex, rowIndex) => {
    const item = forest.items[activityIndex];
    const parent = forest.parentIndex[activityIndex];
    const inTree = mode === "tree";
    const column = inTree
      ? tree.column[activityIndex]
      : graph.visibleLane[activityIndex];
    return {
      activity: item.activity,
      id: item.id,
      row: rowIndex,
      order: activityIndex,
      seq: item.seq,
      kind: activityKind(item.activity.kind),
      state: activityState(item.activity.state),
      lane: graph.lane[activityIndex],
      visibleLane: graph.visibleLane[activityIndex],
      laneClamped: graph.laneClamped[activityIndex],
      depth: forest.depth[activityIndex],
      indent: tree.column[activityIndex],
      indentClamped: forest.depth[activityIndex] > maxIndent,
      column,
      parent: parent !== null ? forest.items[parent].id : null,
      missingParent: forest.missingParent[activityIndex],
      cycleBroken: forest.cycleBroken[activityIndex],
      hasChildren: forest.children[activityIndex].length > 0,
      hasLaterSibling: forest.hasLaterSibling[activityIndex],
      through: inTree ? tree.through[activityIndex] : graph.through[activityIndex],
      top: inTree ? tree.top[activityIndex] : graph.top[activityIndex],
      bottom: inTree ? tree.bottom[activityIndex] : graph.bottom[activityIndex],
      elbowFrom: inTree ? tree.elbowFrom[activityIndex] : null,
    };
  });

  const positionOf = (activityIndex: number) =>
    mode === "tree" ? tree.position[activityIndex] : activityIndex;
  const columnOf = (activityIndex: number) =>
    mode === "tree"
      ? tree.column[activityIndex]
      : graph.visibleLane[activityIndex];

  const nextInLane = new Map<number, number>();
  const connected = new Set<number>();
  for (let i = 0; i < count; i++) {
    const parent = forest.parentIndex[i];
    const previous = nextInLane.get(graph.lane[i]);
    if (parent !== null && parent === previous) connected.add(i);
    nextInLane.set(graph.lane[i], i);
  }
  const edges: ActivityGraphEdge[] = edgeDrafts(forest).map((draft) => {
    const fromRow = positionOf(draft.from);
    const toRow = positionOf(draft.to);
    const fromColumn = columnOf(draft.from);
    const toColumn = columnOf(draft.to);
    const direction =
      toRow > fromRow ? "down" : toRow < fromRow ? "up" : "same";
    const drawn = draft.structural
      ? mode === "graph" &&
        (!connected.has(draft.to) || toRow < fromRow)
      : true;
    const fromId = forest.items[draft.from].id;
    const toId = forest.items[draft.to].id;
    return {
      id: `${fromId}|${draft.kind}|${toId}`,
      kind: draft.kind,
      rawKind: draft.rawKind,
      role: activityEdgeRole(draft.kind),
      from: fromId,
      to: toId,
      fromRow,
      toRow,
      fromColumn,
      toColumn,
      direction,
      drawn,
    };
  });

  const columns =
    count === 0
      ? 0
      : mode === "tree"
        ? tree.columnCount
        : graph.visibleLaneCount;
  const gutterWidth =
    columns === 0
      ? 0
      : mode === "tree"
        ? COMPACT_INDENT_PADDING * 2 + Math.max(0, columns - 1) * COMPACT_INDENT_STEP
        : LANE_PADDING * 2 + Math.max(0, columns - 1) * LANE_WIDTH;
  const clamped =
    mode === "tree"
      ? rows.some((row) => row.indentClamped)
      : rows.some((row) => row.laneClamped);

  return {
    mode,
    width,
    rows,
    edges,
    laneCount: graph.laneCount,
    columns,
    gutterWidth,
    rowHeight:
      mode === "tree" ? ACTIVITY_COMPACT_ROW_HEIGHT : ACTIVITY_ROW_HEIGHT,
    maxDepth: tree.maxDepth,
    maxLanes,
    maxIndent,
    duplicateCount: forest.duplicateCount,
    clamped,
  };
}

/** Keep roots, active paths and anything the user must decide. An orphan is a
 * visible entry point, not evidence that two unrelated calls belong together. */
export function glanceActivities(items: Activity[], requested: string[]): Activity[] {
  const byId = new Map(items.map(a => [a.id, a]));
  const visible = new Set<string>();
  const paths = [...requested];
  for (const a of items) {
    if (!a.parent || !byId.has(a.parent) || a.state === "running" || a.state === "waiting") {
      paths.push(a.id);
    }
    if (a.state === "running" || a.state === "waiting") {
      for (const edge of a.edges ?? []) if (edge.kind === "awaits") paths.push(edge.target);
    }
  }
  for (const id of paths) {
    let cursor = byId.get(id);
    while (cursor && !visible.has(cursor.id)) {
      visible.add(cursor.id);
      cursor = cursor.parent ? byId.get(cursor.parent) : undefined;
    }
  }
  return items.filter(a => visible.has(a.id));
}
