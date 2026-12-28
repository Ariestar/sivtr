import { expect, test } from "nsh/test";
import type { Activity } from "../lib/attention";
import {
  ACTIVITY_COMPACT_ROW_HEIGHT,
  ACTIVITY_ROW_HEIGHT,
  COMPACT_INDENT_PADDING,
  COMPACT_INDENT_STEP,
  LANE_PADDING,
  LANE_WIDTH,
  activityColumnX,
  activityEdgeRole,
  activityKind,
  activityState,
  activityStateTone,
  layoutActivities,
  glanceActivities,
  maxIndentForWidth,
  maxLanesForWidth,
} from "./activity-layout";

function act(
  id: string,
  seq: number,
  extra: Partial<Activity> = {},
): Activity {
  return {
    id,
    thread: "thread-1",
    kind: "agent",
    title: id,
    state: "completed",
    seq,
    ...extra,
  };
}

test("orders by seq, drops duplicate ids, and ignores unknown or self edges", () => {
  const layout = layoutActivities([
    act("b", 2, {
      parent: "a",
      kind: "terminal",
      state: "running",
      edges: [{ kind: "return", target: "a" }],
    }),
    act("a", 1, {
      edges: [
        { kind: "wait", target: "missing" },
        { kind: "wait", target: "a" },
        { kind: "fork", target: "b" },
      ],
    }),
    act("b", 9, {
      title: "late duplicate",
      parent: "ghost",
      edges: [{ kind: "return", target: "a" }],
    }),
    act("c", 3, { kind: "check", state: "waiting" }),
  ]);
  expect(layout.rows.map((row) => row.id)).toEqual(["a", "b", "c"]);
  expect(layout.rows.map((row) => row.order)).toEqual([0, 1, 2]);
  expect(layout.duplicateCount).toBe(1);
  expect(layout.rows[1]?.activity.title).toBe("b");
  expect(layout.rows[1]?.kind).toBe("terminal");
  expect(layout.rows[1]?.state).toBe("running");
  expect(layout.rows[2]?.kind).toBe("check");
  expect(layout.rows[2]?.state).toBe("waiting");
  expect(layout.edges.map((edge) => `${edge.from}:${edge.kind}:${edge.to}`)).toEqual([
    "a:parent:b",
    "a:fork:b",
    "b:return:a",
  ]);
});

test("keeps a linear parent chain in one stable lane", () => {
  const layout = layoutActivities([
    act("a", 1),
    act("b", 2, { parent: "a", kind: "subagent", state: "running" }),
    act("c", 3, { parent: "b", kind: "terminal" }),
  ]);
  expect(layout.mode).toBe("graph");
  expect(layout.rowHeight).toBe(ACTIVITY_ROW_HEIGHT);
  expect(layout.laneCount).toBe(1);
  expect(layout.columns).toBe(1);
  expect(layout.rows.map((row) => row.id)).toEqual(["a", "b", "c"]);
  expect(layout.rows.map((row) => row.lane)).toEqual([0, 0, 0]);
  expect(layout.rows.map((row) => row.visibleLane)).toEqual([0, 0, 0]);
  expect(layout.rows.map((row) => row.depth)).toEqual([0, 1, 2]);
  expect(layout.rows[0]?.top).toEqual([]);
  expect(layout.rows[0]?.bottom).toEqual([0]);
  expect(layout.rows[1]?.top).toEqual([0]);
  expect(layout.rows[1]?.bottom).toEqual([0]);
  expect(layout.rows[2]?.top).toEqual([0]);
  expect(layout.rows[2]?.bottom).toEqual([]);
  expect(layout.rows.every((row) => row.through.length === 0)).toBe(true);
  const parents = layout.edges.filter((edge) => edge.kind === "parent");
  expect(parents).toHaveLength(2);
  expect(parents.every((edge) => !edge.drawn && edge.direction === "down")).toBe(true);
  expect(layout.gutterWidth).toBe(LANE_PADDING * 2);
  expect(activityColumnX("graph", 0)).toBe(LANE_PADDING);
});

test("forks later siblings onto new lanes, recycles ended lanes, and draws fork curves", () => {
  const layout = layoutActivities([
    act("root", 1, { state: "running" }),
    act("first", 2, { parent: "root", kind: "subagent" }),
    act("second", 3, { parent: "root", kind: "subagent" }),
    act("third", 4, { parent: "root", kind: "terminal" }),
  ]);
  expect(layout.laneCount).toBe(2);
  expect(layout.columns).toBe(2);
  expect(layout.rows.map((row) => row.id)).toEqual([
    "root",
    "first",
    "second",
    "third",
  ]);
  expect(layout.rows.map((row) => row.lane)).toEqual([0, 0, 1, 1]);
  expect(layout.rows.map((row) => row.visibleLane)).toEqual([0, 0, 1, 1]);
  expect(layout.rows[0]?.bottom).toEqual([0]);
  expect(layout.rows[1]?.top).toEqual([0]);
  expect(layout.rows[2]?.top).toEqual([]);
  expect(layout.rows[3]?.top).toEqual([]);
  const parents = layout.edges.filter((edge) => edge.kind === "parent");
  expect(
    parents.map((edge) => [
      edge.from,
      edge.to,
      edge.fromColumn,
      edge.toColumn,
      edge.drawn,
    ]),
  ).toEqual([
    ["root", "first", 0, 0, false],
    ["root", "second", 0, 1, true],
    ["root", "third", 0, 1, true],
  ]);
  expect(layout.gutterWidth).toBe(LANE_PADDING * 2 + LANE_WIDTH);
});

test("keeps concurrent branches on separate lanes and releases lanes when they end", () => {
  const layout = layoutActivities([
    act("r1", 1),
    act("r2", 2),
    act("r3", 3),
    act("c1", 4, { parent: "r1", kind: "subagent" }),
    act("r4", 5),
  ]);
  expect(layout.rows.map((row) => row.id)).toEqual(["r1", "r2", "r3", "c1", "r4"]);
  expect(layout.rows.map((row) => row.lane)).toEqual([0, 1, 1, 0, 0]);
  expect(layout.laneCount).toBe(2);
  expect(layout.rows[0]?.bottom).toEqual([0]);
  expect(layout.rows[1]?.top).toEqual([]);
  expect(layout.rows[1]?.through).toEqual([0]);
  expect(layout.rows[2]?.through).toEqual([0]);
  expect(layout.rows[3]?.top).toEqual([0]);
  expect(layout.rows[4]?.top).toEqual([]);
});

test("keeps lane assignments stable across input order and appended activities", () => {
  const base = [
    act("root", 1),
    act("a", 2, { parent: "root" }),
    act("b", 3, { parent: "root" }),
    act("a1", 4, { parent: "a" }),
  ];
  const first = layoutActivities(base);
  const shuffled = layoutActivities([base[2], base[0], base[3], base[1]]);
  expect(first.rows.map((row) => row.id)).toEqual(["root", "a", "b", "a1"]);
  expect(shuffled.rows.map((row) => row.id)).toEqual(["root", "a", "b", "a1"]);
  expect(first.rows.map((row) => row.lane)).toEqual([0, 0, 1, 0]);
  expect(shuffled.rows.map((row) => row.lane)).toEqual([0, 0, 1, 0]);

  const appended = layoutActivities([
    ...base,
    act("b1", 5, { parent: "b" }),
    act("next", 6),
  ]);
  expect(appended.rows.map((row) => row.id)).toEqual([
    "root",
    "a",
    "b",
    "a1",
    "b1",
    "next",
  ]);
  expect(appended.rows.slice(0, 4).map((row) => row.lane)).toEqual(first.rows.map((row) => row.lane));
  expect(appended.rows[4]?.lane).toBe(1);
  expect(appended.rows[5]?.lane).toBe(0);
  expect(appended.laneCount).toBe(2);
});

test("treats missing parents as roots and breaks parent cycles deterministically", () => {
  const layout = layoutActivities([
    act("orphan", 1, { parent: "ghost" }),
    act("loop-a", 2, { parent: "loop-b" }),
    act("loop-b", 3, { parent: "loop-a" }),
    act("self", 4, { parent: "self" }),
  ]);
  expect(layout.rows.map((row) => row.id)).toEqual([
    "orphan",
    "loop-a",
    "loop-b",
    "self",
  ]);
  expect(layout.rows.map((row) => row.parent)).toEqual([null, null, "loop-a", null]);
  expect(layout.rows.map((row) => row.missingParent)).toEqual([
    true,
    false,
    false,
    false,
  ]);
  expect(layout.rows.map((row) => row.cycleBroken)).toEqual([
    false,
    true,
    false,
    true,
  ]);
  expect(layout.rows.map((row) => row.depth)).toEqual([0, 0, 1, 0]);
  expect(layout.laneCount).toBe(1);
  expect(
    layout.edges
      .filter((edge) => edge.kind === "parent")
      .map((edge) => `${edge.from}->${edge.to}`),
  ).toEqual(["loop-a->loop-b"]);
});

test("does not infer relations from thread, job, participant, or version", () => {
  const layout = layoutActivities([
    act("a", 1, { thread: "t", job: "j", participant: "p", version: "v" }),
    act("b", 2, { thread: "t", job: "j", participant: "p", version: "v" }),
  ]);
  expect(layout.rows.map((row) => row.parent)).toEqual([null, null]);
  expect(layout.edges).toEqual([]);
  expect(layout.rows.map((row) => row.lane)).toEqual([0, 0]);
  expect(layout.rows[0]?.bottom).toEqual([]);
  expect(layout.rows[1]?.top).toEqual([]);
});

test("keeps fork, return, and wait edges with kinds and direction", () => {
  const layout = layoutActivities([
    act("main", 1, {
      state: "running",
      edges: [{ kind: "fork", target: "sub" }],
    }),
    act("sub", 2, {
      parent: "main",
      kind: "subagent",
      state: "waiting",
      edges: [
        { kind: "Return", target: "main" },
        { kind: "wait", target: "tool" },
      ],
    }),
    act("tool", 3, { parent: "sub", kind: "tool", state: "running" }),
  ]);
  expect(layout.rows.map((row) => row.lane)).toEqual([0, 0, 0]);
  expect(
    layout.edges.map(
      (edge) =>
        `${edge.from}:${edge.kind}:${edge.to}:${edge.direction}:${edge.drawn}`,
    ),
  ).toEqual([
    "main:parent:sub:down:false",
    "sub:parent:tool:down:false",
    "main:fork:sub:down:true",
    "sub:return:main:up:true",
    "sub:wait:tool:down:true",
  ]);
  expect(layout.edges.find((edge) => edge.kind === "return")?.rawKind).toBe(
    "Return",
  );
});

test("deduplicates declared edges and keeps declared parent links distinct", () => {
  const layout = layoutActivities([
    act("a", 1, {
      edges: [
        { kind: " Wait ", target: "b" },
        { kind: "wait", target: "b" },
        { kind: "fork", target: "b" },
        { kind: "wait", target: "missing" },
      ],
    }),
    act("b", 2, {
      parent: "a",
      edges: [{ kind: "parent", target: "a" }],
    }),
  ]);
  expect(layout.edges.map((edge) => `${edge.from}:${edge.kind}:${edge.to}`)).toEqual([
    "a:parent:b",
    "a:wait:b",
    "a:fork:b",
    "b:parent:a",
  ]);
  expect(layout.edges.find((edge) => edge.kind === "wait")?.rawKind).toBe("Wait");
});

test("handles deep parent chains without recursion or unbounded indent", () => {
  const count = 600;
  const items: Activity[] = [];
  for (let index = 0; index < count; index += 1) {
    items.push(
      act(`n${index}`, index + 1, {
        ...(index === 0 ? {} : { parent: `n${index - 1}` }),
        kind: index % 2 === 0 ? "subagent" : "terminal",
      }),
    );
  }
  const graph = layoutActivities(items);
  expect(graph.rows).toHaveLength(count);
  expect(graph.laneCount).toBe(1);
  expect(graph.rows.every((row) => row.lane === 0)).toBe(true);
  expect(graph.rows[count - 1]?.id).toBe(`n${count - 1}`);
  expect(graph.rows[count - 1]?.depth).toBe(count - 1);

  const tree = layoutActivities(items, { compact: true });
  expect(tree.rows).toHaveLength(count);
  expect(tree.maxDepth).toBe(count - 1);
  expect(tree.rows[0]?.id).toBe("n0");
  expect(tree.rows[count - 1]?.id).toBe(`n${count - 1}`);
  expect(tree.rows.every((row) => row.indent <= tree.maxIndent)).toBe(true);
  expect(tree.rows[count - 1]?.indent).toBe(tree.maxIndent);
  expect(tree.rows[count - 1]?.indentClamped).toBe(true);
  expect(tree.clamped).toBe(true);
  expect(tree.columns).toBe(tree.maxIndent + 1);
  expect(tree.gutterWidth).toBe(
    COMPACT_INDENT_PADDING * 2 + (tree.columns - 1) * COMPACT_INDENT_STEP,
  );
  expect(tree.rows[count - 1]?.top).toEqual([tree.maxIndent]);
});

test("clamps lanes and compact indent to narrow rails while fitting 290px", () => {
  expect(maxLanesForWidth(290)).toBe(4);
  expect(maxLanesForWidth(120)).toBe(1);
  expect(maxIndentForWidth(290)).toBe(4);
  expect(maxIndentForWidth(120)).toBe(0);
  expect(maxIndentForWidth(200)).toBe(2);
  expect(activityColumnX("graph", 3)).toBe(LANE_PADDING + 3 * LANE_WIDTH);
  expect(activityColumnX("tree", 2)).toBe(COMPACT_INDENT_PADDING + 2 * COMPACT_INDENT_STEP);

  const items = [
    act("root", 1, { state: "running" }),
    act("a", 2, { parent: "root" }),
    act("b", 3, { parent: "root" }),
    act("c", 4, { parent: "root" }),
    act("d", 5, { parent: "root" }),
    act("a1", 6, { parent: "a" }),
    act("b1", 7, { parent: "b" }),
    act("c1", 8, { parent: "c" }),
    act("d1", 9, { parent: "d" }),
  ];
  const wide = layoutActivities(items, { width: 290 });
  expect(wide.laneCount).toBe(4);
  expect(wide.columns).toBe(4);
  expect(wide.clamped).toBe(false);
  expect(wide.rows.map((row) => row.visibleLane)).toEqual([
    0, 0, 1, 2, 3, 0, 1, 2, 3,
  ]);
  expect(wide.gutterWidth).toBe(
    LANE_PADDING * 2 + (wide.columns - 1) * LANE_WIDTH,
  );
  expect(wide.gutterWidth).toBe(64);

  const narrow = layoutActivities(items, { width: 120 });
  expect(narrow.columns).toBe(1);
  expect(narrow.rows.every((row) => row.visibleLane === 0)).toBe(true);
  expect(narrow.rows.every((row) => row.laneClamped === (row.lane > 0))).toBe(true);
  expect(narrow.rows.some((row) => row.laneClamped)).toBe(true);
  expect(narrow.clamped).toBe(true);
  expect(narrow.gutterWidth).toBe(LANE_PADDING * 2);
  expect(
    narrow.edges.every(
      (edge) => edge.fromColumn < narrow.columns && edge.toColumn < narrow.columns,
    ),
  ).toBe(true);

  const midNarrow = layoutActivities(items, { width: 190 });
  expect(midNarrow.columns).toBe(2);
  expect(midNarrow.rows.map((row) => row.visibleLane)).toEqual([
    0, 0, 1, 1, 1, 0, 1, 1, 1,
  ]);
  expect(midNarrow.rows.map((row) => row.laneClamped)).toEqual([
    false, false, false, true, true, false, false, true, true,
  ]);
  expect(midNarrow.clamped).toBe(true);

  const compactNarrow = layoutActivities(items, { compact: true, width: 120 });
  expect(compactNarrow.columns).toBe(1);
  expect(compactNarrow.rows.every((row) => row.indent === 0)).toBe(true);
  expect(compactNarrow.rows.some((row) => row.indentClamped)).toBe(true);
  expect(compactNarrow.clamped).toBe(true);
  expect(compactNarrow.gutterWidth).toBe(COMPACT_INDENT_PADDING * 2);
});

test("lays out compact mode as a depth-first tree with clamped indent guides", () => {
  const layout = layoutActivities(
    [
      act("r", 1),
      act("a", 2, { parent: "r", kind: "subagent" }),
      act("b", 3, {
        parent: "r",
        kind: "tool",
        edges: [{ kind: "wait", target: "a1" }],
      }),
      act("a1", 4, { parent: "a", kind: "terminal" }),
    ],
    { compact: true },
  );
  expect(layout.mode).toBe("tree");
  expect(layout.rowHeight).toBe(ACTIVITY_COMPACT_ROW_HEIGHT);
  expect(layout.rows.map((row) => row.id)).toEqual(["r", "a", "a1", "b"]);
  expect(layout.rows.map((row) => row.order)).toEqual([0, 1, 3, 2]);
  expect(layout.rows.map((row) => row.depth)).toEqual([0, 1, 2, 1]);
  expect(layout.rows.map((row) => row.indent)).toEqual([0, 1, 2, 1]);
  expect(layout.rows.map((row) => row.column)).toEqual([0, 1, 2, 1]);
  expect(layout.rows.map((row) => row.elbowFrom)).toEqual([null, 0, 1, 0]);
  expect(layout.rows.map((row) => row.through)).toEqual([[], [], [0], []]);
  expect(layout.rows.map((row) => row.top)).toEqual([[], [0], [1], [0]]);
  expect(layout.rows.map((row) => row.bottom)).toEqual([[0], [0, 1], [], []]);
  expect(layout.columns).toBe(3);
  expect(layout.gutterWidth).toBe(
    COMPACT_INDENT_PADDING * 2 + 2 * COMPACT_INDENT_STEP,
  );
  expect(layout.maxDepth).toBe(2);
  expect(layout.clamped).toBe(false);

  const parents = layout.edges.filter((edge) => edge.kind === "parent");
  expect(parents.every((edge) => !edge.drawn)).toBe(true);
  expect(
    parents.map((edge) => [
      edge.from,
      edge.to,
      edge.fromRow,
      edge.toRow,
      edge.fromColumn,
      edge.toColumn,
    ]),
  ).toEqual([
    ["r", "a", 0, 1, 0, 1],
    ["r", "b", 0, 3, 0, 1],
    ["a", "a1", 1, 2, 1, 2],
  ]);
  const wait = layout.edges.find((edge) => edge.kind === "wait");
  expect(wait?.drawn).toBe(true);
  expect(wait?.direction).toBe("up");
  expect([wait?.fromRow, wait?.toRow]).toEqual([3, 2]);
  expect([wait?.fromColumn, wait?.toColumn]).toEqual([1, 2]);

  const graph = layoutActivities([
    act("r", 1),
    act("a", 2, { parent: "r" }),
    act("b", 3, { parent: "r" }),
    act("a1", 4, { parent: "a" }),
  ]);
  expect(graph.rows.map((row) => row.id)).toEqual(["r", "a", "b", "a1"]);
});

test("classifies declared edge kinds for fork, return, await, and reference roles", () => {
  expect(activityEdgeRole("awaits")).toBe("wait");
  expect(activityEdgeRole("returns")).toBe("return");
  expect(activityEdgeRole("references")).toBe("reference");
  expect(activityEdgeRole("fork")).toBe("fork");
  expect(activityEdgeRole("parent")).toBe("parent");
  expect(activityEdgeRole("mystery")).toBe("other");
  expect(activityEdgeRole(undefined)).toBe("other");

  const layout = layoutActivities(
    [
      act("root", 1, { kind: "agent", state: "running" }),
      act("tool", 2, {
        parent: "root",
        kind: "tool",
        state: "running",
        edges: [{ kind: "awaits", target: "other" }],
      }),
      act("other", 3, {
        parent: "root",
        kind: "terminal",
        state: "running",
        edges: [
          { kind: "returns", target: "tool" },
          { kind: "references", target: "root" },
        ],
      }),
    ],
    { compact: true },
  );
  expect(
    layout.edges.map((edge) => [edge.from, edge.kind, edge.to, edge.role]),
  ).toEqual([
    ["root", "parent", "tool", "parent"],
    ["root", "parent", "other", "parent"],
    ["tool", "awaits", "other", "wait"],
    ["other", "returns", "tool", "return"],
    ["other", "references", "root", "reference"],
  ]);
  expect(layout.edges.every((edge) => edge.drawn === (edge.kind !== "parent"))).toBe(true);
});

test("normalizes kinds and states without inventing values", () => {
  expect(activityKind("agent")).toBe("agent");
  expect(activityKind("SubAgent")).toBe("subagent");
  expect(activityKind(" terminal ")).toBe("terminal");
  expect(activityKind("tool")).toBe("tool");
  expect(activityKind("check")).toBe("check");
  expect(activityKind("mystery")).toBe("other");
  expect(activityKind(undefined)).toBe("other");
  expect(activityState("running")).toBe("running");
  expect(activityState("WAITING")).toBe("waiting");
  expect(activityState("completed")).toBe("completed");
  expect(activityState("failed")).toBe("failed");
  expect(activityState("cancelled")).toBe("cancelled");
  expect(activityState("paused")).toBe("unknown");
  expect(activityStateTone("running")).toBe("verified");
  expect(activityStateTone("waiting")).toBe("warn");
  expect(activityStateTone("failed")).toBe("danger");
  expect(activityStateTone("completed")).toBe("muted");
  expect(activityStateTone("cancelled")).toBe("muted");
  expect(activityStateTone("unknown")).toBe("muted");
  const layout = layoutActivities([
    act("x", 1, { kind: "Mystery", state: "paused" }),
  ]);
  expect(layout.rows[0]?.kind).toBe("other");
  expect(layout.rows[0]?.state).toBe("unknown");
  expect(layout.rows[0]?.lane).toBe(0);
});

test("returns an empty graph for no activities", () => {
  const layout = layoutActivities([]);
  expect(layout.rows).toEqual([]);
  expect(layout.edges).toEqual([]);
  expect(layout.laneCount).toBe(0);
  expect(layout.columns).toBe(0);
  expect(layout.gutterWidth).toBe(0);
  expect(layout.maxDepth).toBe(0);
  expect(layout.clamped).toBe(false);
  expect(layout.mode).toBe("graph");
  expect(layout.rowHeight).toBe(ACTIVITY_ROW_HEIGHT);
});


test("Glance keeps live and actionable paths without replaying resolved branches", () => {
  const items = [
    act("a", 1), act("b", 2, {parent:"a",state:"completed"}),
    act("c", 3, {parent:"b",state:"failed"}),
    act("d", 4, {parent:"a",state:"completed"}),
    act("e", 5, {parent:"d",state:"running"}),
    act("f", 6, {parent:"missing",state:"completed"}),
  ];
  expect(glanceActivities(items, []).map(a => a.id)).toEqual(["a", "d", "e", "f"]);
  expect(glanceActivities(items, ["c"]).map(a => a.id)).toEqual(["a", "b", "c", "d", "e", "f"]);
});


test("a late child cannot displace an already painted independent root", () => {
  const roots = [act("a",1),act("b",2)];
  const before = layoutActivities(roots);
  const previousLanes = new Map(before.rows.map(row => [row.id,row.lane]));
  const next = layoutActivities([...roots,act("c",3,{parent:"a"})],{previousLanes});
  expect(next.rows.map(row => row.lane)).toEqual([0,0,1]);
  expect(next.rows[1]?.top).toEqual([]);
  expect(next.edges[0]?.drawn).toBe(true);
});
