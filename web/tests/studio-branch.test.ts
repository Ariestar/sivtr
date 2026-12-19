import { describe, expect, test } from "bun:test";
import {
  BRANCH_GRAPH_EDGE_LIMIT,
  BRANCH_GRAPH_NODE_LIMIT,
  branchEdgeSummary,
  branchNodeTitle,
  compareForkPoints,
  compareForkSummary,
  compareSourceChanges,
  describeInsertPosition,
  describeSelector,
  diffSummary,
  edgeProvenanceLabel,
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
  type StudioBranchNode,
} from "../lib/studio-branch";

const REV_A = "a".repeat(64);
const REV_B = "b".repeat(64);
const REV_C = "c".repeat(64);
const REV_D = "d".repeat(64);

function node(
  id: string,
  kind: string,
  extra: Partial<StudioBranchNode> = {},
): StudioBranchNode {
  return { id, kind, parents: [], children: [], ...extra };
}

function graph(nodes: StudioBranchNode[], edges: Omit<StudioBranchGraph["edges"][number], "diff">[] = []): StudioBranchGraph {
  return {
    nodes,
    edges: edges.map((edge) => ({ ...edge, diff: null })),
    cycles: [],
    duplicates: [],
    warnings: [],
    node_count: nodes.length,
    edge_count: edges.length,
  };
}

describe("branch graph layout and bounds", () => {
  test("lays out a multi-parent DAG by longest parent depth deterministically", () => {
    const fixture = graph(
      [
        node(`revision:${REV_B}`, "revision", { revision: REV_B }),
        node(`revision:${REV_A}`, "revision", { revision: REV_A }),
        node(`revision:${REV_C}`, "revision", {
          revision: REV_C,
          parents: [`revision:${REV_A}`, `revision:${REV_B}`],
        }),
        node(`revision:${REV_D}`, "revision", {
          revision: REV_D,
          parents: [`revision:${REV_C}`],
        }),
        node("branch:claude/demo", "branch", {
          canonical_id: "claude/demo",
          revision: REV_A,
          parents: [`revision:${REV_A}`],
        }),
      ],
      [
        { from: `revision:${REV_A}`, to: `revision:${REV_C}`, relation: "merge" },
        { from: `revision:${REV_B}`, to: `revision:${REV_C}`, relation: "merge" },
        { from: `revision:${REV_C}`, to: `revision:${REV_D}`, relation: "derive" },
        { from: `revision:${REV_A}`, to: "branch:claude/demo", relation: "fork" },
      ],
    );
    const layout = layoutBranchGraph(fixture);
    expect(layout.truncated).toBe(false);
    expect(layout.hiddenNodes).toBe(0);
    expect(layout.hiddenEdges).toBe(0);
    expect(layout.depthById[`revision:${REV_A}`]).toBe(0);
    expect(layout.depthById[`revision:${REV_B}`]).toBe(0);
    expect(layout.depthById[`revision:${REV_C}`]).toBe(1);
    expect(layout.depthById["branch:claude/demo"]).toBe(1);
    expect(layout.depthById[`revision:${REV_D}`]).toBe(2);
    expect(layout.nodes.map((entry) => entry.id)).toEqual([
      `revision:${REV_A}`,
      `revision:${REV_B}`,
      `branch:claude/demo`,
      `revision:${REV_C}`,
      `revision:${REV_D}`,
    ]);
    expect(layout.edges).toHaveLength(4);
  });

  test("windows large graphs and bounds visible edges with hidden counts", () => {
    const nodes = Array.from({ length: 100 }, (_, index) =>
      node(`revision:${String(index).padStart(4, "0")}`, "revision", {
        revision: `${String(index).padStart(4, "0")}`.padEnd(64, "0"),
      }),
    );
    const edges = nodes.slice(1).flatMap((entry, index) => [
      { from: nodes[index].id, to: entry.id, relation: "derive" },
      { from: nodes[Math.max(0, index - 1)].id, to: entry.id, relation: "derive" },
    ]);
    const layout = layoutBranchGraph(graph(nodes, edges));
    expect(layout.totalNodes).toBe(100);
    expect(layout.totalEdges).toBe(edges.length);
    expect(layout.nodes).toHaveLength(BRANCH_GRAPH_NODE_LIMIT);
    expect(layout.hiddenNodes).toBe(100 - BRANCH_GRAPH_NODE_LIMIT);
    expect(layout.edges.length).toBeLessThanOrEqual(BRANCH_GRAPH_EDGE_LIMIT);
    expect(layout.hiddenEdges).toBe(edges.length - layout.edges.length);
    expect(layout.truncated).toBe(true);
    expect(layout.depthById[nodes[0].id]).toBe(0);
    expect(layout.edges.every((edge) =>
      layout.nodes.some((entry) => entry.id === edge.from)
      && layout.nodes.some((entry) => entry.id === edge.to))).toBe(true);
  });

  test("terminates on cycles and self-edges without losing nodes", () => {
    const cyclic = graph(
      [
        node(`revision:${REV_A}`, "revision", { revision: REV_A }),
        node(`revision:${REV_B}`, "revision", { revision: REV_B }),
      ],
      [
        { from: `revision:${REV_A}`, to: `revision:${REV_B}`, relation: "derive" },
        { from: `revision:${REV_B}`, to: `revision:${REV_A}`, relation: "derive" },
        { from: `revision:${REV_A}`, to: `revision:${REV_A}`, relation: "self" },
        { from: "revision:missing", to: `revision:${REV_B}`, relation: "orphan" },
      ],
    );
    const layout = layoutBranchGraph(cyclic, { maxNodes: 10, maxEdges: 10 });
    expect(layout.nodes).toHaveLength(2);
    expect(layout.depthById[`revision:${REV_A}`]).toBe(0);
    expect(layout.depthById[`revision:${REV_B}`]).toBe(0);
    expect(Number.isFinite(layout.depthById[`revision:${REV_B}`])).toBe(true);
    expect(layout.edges.every((edge) => edge.from !== edge.to)).toBe(true);
    expect(layout.hiddenEdges).toBeGreaterThan(0);
  });
});

describe("branch graph keyboard intent", () => {
  test("moves, jumps, selects and clears within bounds", () => {
    const base = { key: "ArrowDown", count: 3, focus: -1 };
    expect(graphKeyIntent({ ...base, key: "ArrowDown" })).toEqual({ type: "focus", index: 0 });
    expect(graphKeyIntent({ ...base, key: "j" })).toEqual({ type: "focus", index: 0 });
    expect(graphKeyIntent({ ...base, key: "ArrowUp" })).toEqual({ type: "focus", index: 0 });
    expect(graphKeyIntent({ ...base, key: "k", focus: 2 })).toEqual({ type: "focus", index: 1 });
    expect(graphKeyIntent({ ...base, key: "ArrowDown", focus: 2 })).toEqual({ type: "focus", index: 2 });
    expect(graphKeyIntent({ ...base, key: "ArrowUp", focus: 0 })).toEqual({ type: "focus", index: 0 });
    expect(graphKeyIntent({ ...base, key: "Home", focus: 2 })).toEqual({ type: "focus", index: 0 });
    expect(graphKeyIntent({ ...base, key: "End", focus: 0 })).toEqual({ type: "focus", index: 2 });
    expect(graphKeyIntent({ ...base, key: "Enter", focus: 1 })).toEqual({ type: "select", index: 1 });
    expect(graphKeyIntent({ ...base, key: " ", focus: 1 })).toEqual({ type: "select", index: 1 });
    expect(graphKeyIntent({ ...base, key: "Enter", focus: -1 })).toEqual({ type: "focus", index: 0 });
    expect(graphKeyIntent({ ...base, key: "Escape", focus: 1 })).toEqual({ type: "clear" });
    expect(graphKeyIntent({ ...base, key: "ArrowDown", ctrlKey: true })).toBeNull();
    expect(graphKeyIntent({ ...base, key: "ArrowDown", metaKey: true })).toBeNull();
    expect(graphKeyIntent({ ...base, key: "ArrowDown", altKey: true })).toBeNull();
    expect(graphKeyIntent({ ...base, key: "x" })).toBeNull();
    expect(graphKeyIntent({ key: "ArrowDown", count: 0, focus: -1 })).toBeNull();
  });
});

describe("selectors, labels and compare summaries", () => {
  test("derives immutable version selectors and graph focus fields from nodes", () => {
    const branch = node("branch:claude/demo", "branch", {
      canonical_id: "claude/demo",
      revision: REV_A,
    });
    const revision = node(`revision:${REV_B}`, "revision", { revision: REV_B });
    const source = node("source:claude/demo@" + REV_A, "source", {
      canonical_id: "claude/demo",
      snapshot_revision: REV_A,
    });
    const session = node("session:claude/demo", "session", { canonical_id: "claude/demo" });
    expect(versionSelectorForNode(branch)).toBe("branch:claude/demo");
    expect(versionSelectorForNode(revision)).toBe(`revision:${REV_B}`);
    expect(versionSelectorForNode(source)).toBeNull();
    expect(versionSelectorForNode(session)).toBeNull();
    expect(graphFocusForNode(branch)).toEqual({ branch: "claude/demo" });
    expect(graphFocusForNode(revision)).toEqual({ revision: REV_B });
    expect(graphFocusForNode(source)).toBeNull();
    expect(workspaceSelectorForLink({ target: { kind: "branch", id: "claude/demo" } })).toBe(
      "branch:claude/demo",
    );
    expect(workspaceSelectorForLink({ target: { kind: "revision", id: REV_A } })).toBe(
      `revision:${REV_A}`,
    );
    expect(workspaceSelectorForLink({ target: { kind: "source", id: "x" } })).toBeNull();
  });

  test("formats node, selector, edge and diff labels for multi-parent data", () => {
    const revision = node(`revision:${REV_A}`, "revision", {
      revision: REV_A,
      views: ["work"],
    });
    const branch = node("branch:claude/demo", "branch", { canonical_id: "claude/demo" });
    expect(branchNodeTitle(revision)).toBe(`revision ${REV_A.slice(0, 12)} · view work`);
    expect(branchNodeTitle(branch)).toBe("branch claude/demo");
    expect(branchNodeTitle(node("source:claude/demo@" + REV_A, "source", {
      canonical_id: "claude/demo",
      snapshot_revision: REV_A,
    }))).toBe(`source claude/demo @ ${REV_A.slice(0, 12)}`);
    expect(describeSelector(`revision:${REV_A}`, [revision])).toBe(
      `revision ${REV_A.slice(0, 12)} · view work`,
    );
    expect(describeSelector("branch:claude/demo", [branch])).toBe("branch claude/demo");
    expect(describeSelector(`revision:${REV_D}`, [revision])).toBe(
      `revision ${REV_D.slice(0, 12)}`,
    );
    expect(diffSummary(null)).toBe("no diff");
    expect(diffSummary({ changed: 1, added: 2, removed: 3, unchanged: 4 })).toBe("+2 -3 ~1 =4");
    expect(diffSummary({ changed: 0, added: 0, removed: 0, unchanged: 0 })).toBe("no changes");
    expect(edgeProvenanceLabel({ uses: [{ role: "base" }, { role: "source" }] })).toBe(
      "parents: base, source",
    );
    expect(edgeProvenanceLabel({ role: "fork", revision: REV_A })).toBe(
      `fork of ${REV_A.slice(0, 12)}`,
    );
    expect(edgeProvenanceLabel({ items: 2 })).toBe("2 source item(s)");
    const summary = branchEdgeSummary(
      {
        from: `revision:${REV_A}`,
        to: "branch:claude/demo",
        relation: "fork",
        provenance: { role: "fork", revision: REV_A },
        diff: { changed: 0, added: 1, removed: 0, unchanged: 2 },
      },
      (id) => (id === `revision:${REV_A}` ? "rev A" : "branch demo"),
    );
    expect(summary).toBe(
      `rev A → branch demo · fork · fork of ${REV_A.slice(0, 12)} · diff +1 =2`,
    );
  });

  test("reports single and multiple fork points and changed shared sources", () => {
    const baseCompare = {
      relationship: "diverged",
      first_fork_point: `revision:${REV_A}`,
      first_fork_points: [`revision:${REV_A}`],
      common_ancestors: [`revision:${REV_A}`],
      common_sources: [
        {
          source: "same",
          left_snapshots: [REV_A],
          right_snapshots: [REV_A],
          snapshots_match: true,
        },
        {
          source: "changed",
          left_snapshots: [REV_A],
          right_snapshots: [REV_B],
          snapshots_match: false,
        },
      ],
      source_changed: true,
    } as unknown as StudioBranchCompare;
    expect(relationshipLabel("diverged")).toBe("Diverged from a common ancestor");
    expect(relationshipLabel("invented")).toBe("invented");
    expect(compareForkPoints(baseCompare)).toEqual([`revision:${REV_A}`]);
    expect(compareForkSummary(baseCompare)).toBe(`First fork point: revision:${REV_A}`);
    expect(compareSourceChanges(baseCompare).map((entry) => entry.source)).toEqual(["changed"]);

    const multi = {
      ...baseCompare,
      first_fork_point: null,
      first_fork_points: [`revision:${REV_A}`, `revision:${REV_B}`],
      common_ancestors: [`revision:${REV_A}`, `revision:${REV_B}`],
    } as StudioBranchCompare;
    expect(compareForkPoints(multi)).toEqual([`revision:${REV_A}`, `revision:${REV_B}`]);
    expect(compareForkSummary(multi)).toContain("Multiple fork points");
    expect(compareForkSummary(multi)).toContain(`revision:${REV_B}`);

    const unrelated = {
      ...baseCompare,
      first_fork_point: null,
      first_fork_points: [],
      common_ancestors: [],
      common_sources: [],
      source_changed: false,
    } as StudioBranchCompare;
    expect(compareForkPoints(unrelated)).toEqual([]);
    expect(compareForkSummary(unrelated)).toBe("No common ancestor or fork point.");
  });
});

describe("merge selection validation and stale preview detection", () => {
  const baseInput = {
    baseRevision: REV_A,
    donorRevision: REV_B,
    baseItemCount: 2,
    donorItemCount: 3,
    selected: [3, 1],
    at: 2,
  };

  test("normalizes selected donor turns and insertion position", () => {
    const valid = validateMergeSelection(baseInput);
    expect(valid.ok).toBe(true);
    if (!valid.ok) return;
    expect(valid.indices).toEqual([1, 3]);
    expect(valid.at).toBe(2);
    expect(valid.key).toBe(`${REV_A}|${REV_B}|1,3|2`);

    const appended = validateMergeSelection({ ...baseInput, at: 3 });
    expect(appended.ok).toBe(true);
    if (appended.ok) expect(appended.at).toBe(3);
  });

  test("rejects invalid bases, donors, selections and insertion positions", () => {
    const cases = [
      [{ ...baseInput, baseRevision: "view:work" }, "immutable base"],
      [{ ...baseInput, donorRevision: "branch:x" }, "donor"],
      [{ ...baseInput, donorItemCount: 0 }, "no turns"],
      [{ ...baseInput, selected: [] }, "at least one"],
      [{ ...baseInput, selected: [0] }, "outside"],
      [{ ...baseInput, selected: [4] }, "outside"],
      [{ ...baseInput, selected: [1, 1] }, "more than once"],
      [{ ...baseInput, at: 0 }, "Insertion position"],
      [{ ...baseInput, at: 4 }, "Insertion position"],
      [{ ...baseInput, at: Number.NaN }, "Insertion position"],
    ] as const;
    for (const [input, message] of cases) {
      const result = validateMergeSelection(input as typeof baseInput);
      expect(result.ok).toBe(false);
      if (!result.ok) expect(result.error).toContain(message);
    }
  });

  test("detects input changes between preview and apply", () => {
    const plan = validateMergeSelection(baseInput);
    expect(plan.ok).toBe(true);
    if (!plan.ok) return;
    const preview = { key: plan.key };
    expect(isMergePreviewCurrent(preview, plan.key)).toBe(true);
    const changedBase = validateMergeSelection({ ...baseInput, baseRevision: REV_C });
    const changedDonor = validateMergeSelection({ ...baseInput, donorRevision: REV_C });
    const changedSelection = validateMergeSelection({ ...baseInput, selected: [1] });
    const changedAt = validateMergeSelection({ ...baseInput, at: 3 });
    for (const changed of [changedBase, changedDonor, changedSelection, changedAt]) {
      expect(changed.ok).toBe(true);
      if (changed.ok) expect(isMergePreviewCurrent(preview, changed.key)).toBe(false);
    }
    expect(isMergePreviewCurrent(preview, null)).toBe(false);
    expect(isMergePreviewCurrent(null, plan.key)).toBe(false);
  });

  test("parses insertion input and validates version names", () => {
    expect(parseInsertPosition("1", 2)).toBe(1);
    expect(parseInsertPosition(" 3 ", 2)).toBe(3);
    expect(parseInsertPosition("0", 2)).toBeNull();
    expect(parseInsertPosition("4", 2)).toBeNull();
    expect(parseInsertPosition("", 2)).toBeNull();
    expect(parseInsertPosition("abc", 2)).toBeNull();
    expect(parseInsertPosition("1.5", 2)).toBeNull();
    expect(parseInsertPosition("-1", 2)).toBeNull();
    expect(describeInsertPosition(3, 2)).toBe("Position 3 appends after the last base item.");
    expect(describeInsertPosition(1, 2)).toBe("Position 1 inserts before the first base item.");
    expect(describeInsertPosition(2, 2)).toBe("Position 2 inserts before base item 2.");
    expect(describeInsertPosition(null, 2)).toContain("between 1 and 3");

    expect(validateVersionName("  merged work  ")).toEqual({ ok: true, name: "merged work" });
    expect(validateVersionName("   ").ok).toBe(false);
    expect(validateVersionName("x".repeat(257)).ok).toBe(false);
    expect(validateVersionName("bad\u0000name").ok).toBe(false);
  });
});
