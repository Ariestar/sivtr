import { expect, test } from "nsh/test";
import type { ThreadVersion } from "../lib/thread";
import { actionSummary, buildVersionGraph, splitCommandLine } from "./thread-model";

function version(
  id: string,
  parents: string[],
  relation = "append",
): ThreadVersion {
  return {
    id,
    parents,
    turns: [],
    created_by: "local",
    created_at: "2026-12-19T10:00:00Z",
    relation,
    labels: [],
    annotations: [],
  };
}

test("builds a linear Version graph in one lane", () => {
  const graph = buildVersionGraph([
    version("v3", ["v2"]),
    version("v2", ["v1"], "edit"),
    version("v1", [], "initial"),
  ]);
  expect(graph.laneCount).toBe(1);
  expect(graph.rows.map((row) => row.lane)).toEqual([0, 0, 0]);
  expect(graph.rows[0]?.top).toEqual([]);
  expect(graph.rows[0]?.bottom).toEqual([0]);
  expect(graph.rows[1]?.top).toEqual([0]);
  expect(graph.rows[1]?.bottom).toEqual([0]);
  expect(graph.rows[2]?.bottom).toEqual([]);
});

test("opens a second lane for a merge Version", () => {
  const graph = buildVersionGraph([
    version("merge", ["main", "side"], "merge"),
    version("side", ["base"], "append"),
    version("main", ["base"], "append"),
    version("base", [], "initial"),
  ]);
  expect(graph.laneCount).toBe(2);
  expect(graph.rows[0]?.lane).toBe(0);
  expect(graph.rows[0]?.edges.some((edge) => edge.to === 1)).toBe(true);
  expect(graph.rows.some((row) => row.through.includes(1))).toBe(true);
});

test("splitCommandLine preserves quoted empty arguments and drops blank lines", () => {
  expect(splitCommandLine("")).toEqual([]);
  expect(splitCommandLine("   \t  ")).toEqual([]);
  expect(splitCommandLine('--label "" tail')).toEqual(["--label", "", "tail"]);
  expect(splitCommandLine("'' \"\" a")).toEqual(["", "", "a"]);
  expect(splitCommandLine('" padded "')).toEqual([" padded "]);
  expect(splitCommandLine("a\"\"b")).toEqual(["ab"]);
});

test("splitCommandLine keeps Windows backslashes and shell-style escapes", () => {  expect(splitCommandLine('git -C "C:\\repo" status')).toEqual([
    "git",
    "-C",
    "C:\\repo",
    "status",
  ]);
  expect(splitCommandLine("git -C C:\\repo status")).toEqual([
    "git",
    "-C",
    "C:\\repo",
    "status",
  ]);
  expect(splitCommandLine("'C:\\repo'")).toEqual(["C:\\repo"]);
  expect(splitCommandLine('"say \\"hi\\"" "c\\\\d"')).toEqual(['say "hi"', "c\\d"]);
  expect(splitCommandLine("two\\ words")).toEqual(["two words"]);
  expect(splitCommandLine('trail\\')).toEqual(["trail\\"]);
});

test("actionSummary groups tool activity into readable counts", () => {
  const summary = actionSummary([
    { key: "a", kind: "action", target: "shell", status: "completed" },
    { key: "b", kind: "action", target: "shell", status: "failed" },
    { key: "c", kind: "action", target: "tool: apply_patch", status: "completed" },
    { key: "d", kind: "action", target: "tool: read_file", status: "completed" },
    { key: "e", kind: "action", target: "mcp: docs/search", status: "completed" },
    { key: "f", kind: "action", target: "agent: reviewer", status: "completed" },
    { key: "g", kind: "message", role: "assistant", text: "done" },
  ]);
  expect(summary).toBe(
    "Ran 2 commands · Edited 1 file · Read 1 file · Called 1 MCP tool · Delegated 1 agent · 1 failed",
  );
  expect(actionSummary([])).toBe("No activity");
  expect(
    actionSummary([{ key: "s", kind: "action", target: "tool: grep", status: "completed" }]),
  ).toBe("Searched once");
});
