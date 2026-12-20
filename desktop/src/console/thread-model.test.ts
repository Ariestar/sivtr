import { expect, test } from "nsh/test";
import type { ThreadVersion } from "../lib/thread";
import { buildVersionGraph } from "./thread-model";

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
