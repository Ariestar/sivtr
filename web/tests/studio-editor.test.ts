import { describe, expect, test } from "bun:test";
import {
  addRangeSelection,
  applyFocusMove,
  buildReadingEntries,
  buildToolPairMap,
  clampDraftFocus,
  collectClipboardEntries,
  defaultEditableField,
  defaultInsertionPosition,
  dragDropTarget,
  executePastePlan,
  expandSelectionWithPairs,
  explainDiffChanges,
  fieldActionSupportsSelection,
  fieldActionTargets,
  fieldTextAtPath,
  foldedPositions,
  invertSelection,
  isFoldedPosition,
  listKeyIntent,
  maskFieldEdits,
  movePermutation,
  normalizeSelection,
  pastedPositions,
  planPaste,
  rangePositions,
  replaceFieldEdit,
  replaceRangeSelection,
  resolveJsonPointer,
  toggleSelection,
  toggleSelectionWithPairs,
  toolPairForPosition,
  visualFields,
  type StudioClipboardEntry,
  type StudioRequestFn,
  type StudioVisualField,
} from "../lib/studio-editor";
import type {
  StudioDiffChange,
  StudioItem,
  StudioItems,
  StudioMark,
  StudioRequestPayload,
} from "../lib/studio";

const REV_A = "a".repeat(64);
const REV_B = "b".repeat(64);
const REV_C = "c".repeat(64);
const REV_T = "d".repeat(64);

function makeItem(
  overrides: Partial<Omit<StudioItem, "value">> & { value: unknown },
): StudioItem {
  return {
    source: "src-a",
    revision: REV_A,
    index: 1,
    kind: "event",
    ...overrides,
  };
}

function messageEvent(index: number, text: string, revision = REV_A): StudioItem {
  return makeItem({
    revision,
    index,
    value: { kind: "message", role: "user", text, at: "2026-01-01T00:00:00Z" },
  });
}

function toolCallEvent(index: number, callId: string | undefined, revision = REV_A): StudioItem {
  const value: Record<string, unknown> = {
    kind: "tool_call",
    name: "Bash",
    input: { command: "ls" },
    status: "completed",
  };
  if (callId !== undefined) value.call_id = callId;
  return makeItem({ revision, index, value });
}

function toolUpdateEvent(index: number, callId: string | undefined, revision = REV_A): StudioItem {
  const value: Record<string, unknown> = {
    kind: "tool_update",
    status: "completed",
    output: "ok",
  };
  if (callId !== undefined) value.call_id = callId;
  return makeItem({ revision, index, value });
}

function recordItem(index: number, revision = REV_A): StudioItem {
  return makeItem({
    kind: "record",
    revision,
    index,
    value: {
      schema_version: 7,
      work_ref: "session/demo/1",
      session: { canonical_id: "demo", path: "demo.jsonl" },
      cwd: "/tmp/project",
      time: { started_at: "2026-01-01T00:00:00Z" },
      status: { outcome: "success" },
      title: "Turn title",
      parts: [
        {
          seq: 1,
          occurred_at: "2026-01-01T00:00:00Z",
          kind: "message",
          role: "user",
          content: { Text: { content: "hello body" } },
        },
        {
          seq: 2,
          kind: "action",
          id: "c1",
          actor: "agent",
          target: { Tool: { name: "read" } },
          title: "read a.rs",
          input: { Text: { content: "read a.rs" } },
          output: [{ content: { Json: { stdout: "ok" } }, start_line: 1 }],
          status: "completed",
          exit_code: 0,
        },
      ],
    },
  });
}

function makeFakeStudio(initial: Record<string, StudioItem[]>) {
  const revisions = new Map(Object.entries(initial));
  const requests: StudioRequestPayload[] = [];
  let counter = 0;
  const request: StudioRequestFn = async (payload) => {
    requests.push(payload);
    if (payload.op === "edit") {
      const items = revisions.get(payload.revision);
      if (!items) throw new Error(`unknown revision ${payload.revision}`);
      if (payload.edits.length !== 1) throw new Error("fake supports one edit at a time");
      const edit = payload.edits[0];
      if (edit.action !== "keep") throw new Error(`unexpected edit ${edit.action}`);
      const next = edit.indices.map((position) => {
        const found = items[position - 1];
        if (!found) throw new Error(`out of range ${position}`);
        return found;
      });
      const revision = `edit-${++counter}`;
      revisions.set(revision, next);
      return { revision, items: next };
    }
    if (payload.op === "compose") {
      const next = payload.revisions.flatMap((revision) => {
        const found = revisions.get(revision);
        if (!found) throw new Error(`unknown revision ${revision}`);
        return found;
      });
      const revision = `compose-${++counter}`;
      revisions.set(revision, next);
      return { revision, items: next };
    }
    throw new Error(`unexpected op ${payload.op}`);
  };
  return { request, revisions, requests };
}

function rawItem(item: StudioItem) {
  return {
    source: item.source,
    revision: item.revision,
    index: item.index,
    kind: item.kind,
    value: item.value,
  };
}

describe("selection and keyboard intent", () => {
  test("ranges and set operations stay sorted, unique, and bounded", () => {
    expect(rangePositions(3, 1)).toEqual([1, 2, 3]);
    expect(rangePositions(1, 1)).toEqual([1]);
    expect(rangePositions(0, 4)).toEqual([]);
    expect(normalizeSelection([3, 1, 3, 0, 9, 2], 3)).toEqual([1, 2, 3]);
    expect(toggleSelection([1, 3], 2, 4)).toEqual([1, 2, 3]);
    expect(toggleSelection([1, 2, 3], 2, 4)).toEqual([1, 3]);
    expect(toggleSelection([1], 9, 4)).toEqual([1]);
    expect(addRangeSelection([4], 1, 3, 5)).toEqual([1, 2, 3, 4]);
    expect(replaceRangeSelection(4, 2, 5)).toEqual([2, 3, 4]);
    expect(invertSelection([1, 3], 4)).toEqual([2, 4]);
    expect(clampDraftFocus(-4, 0)).toBe(-1);
    expect(clampDraftFocus(9, 3)).toBe(2);
  });

  test("focus moves only move the cursor unless extending from an anchor", () => {
    const moved = applyFocusMove({ selected: [1], focus: 0, anchor: 1 }, 2, false, 5);
    expect(moved).toEqual({ selected: [1], focus: 2, anchor: 1 });
    const extended = applyFocusMove({ selected: [1], focus: 0, anchor: 1 }, 3, true, 5);
    expect(extended).toEqual({ selected: [1, 2, 3, 4], focus: 3, anchor: 1 });
    const extendedBack = applyFocusMove(extended, 1, true, 5);
    expect(extendedBack.selected).toEqual([1, 2, 3, 4]);
    expect(extendedBack.focus).toBe(1);
    const fromEmpty = applyFocusMove({ selected: [], focus: -1, anchor: null }, 2, true, 4);
    expect(fromEmpty).toEqual({ selected: [3], focus: 2, anchor: 3 });
  });

  test("keyboard intent covers navigation, toggling, bulk actions, and alt reorder", () => {
    const base = {
      key: "ArrowDown",
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      count: 5,
      focus: 1,
      reorderable: true,
      canExclude: true,
    };
    expect(listKeyIntent(base)).toEqual({ type: "focus", focus: 2, extend: false });
    expect(listKeyIntent({ ...base, key: "j", shiftKey: true })).toEqual({
      type: "focus",
      focus: 2,
      extend: true,
    });
    expect(listKeyIntent({ ...base, key: "ArrowUp" })).toEqual({ type: "focus", focus: 0, extend: false });
    expect(listKeyIntent({ ...base, key: "k" })).toEqual({ type: "focus", focus: 0, extend: false });
    expect(listKeyIntent({ ...base, key: "End" })).toEqual({ type: "focus", focus: 4, extend: false });
    expect(listKeyIntent({ ...base, key: "Home" })).toEqual({ type: "focus", focus: 0, extend: false });
    expect(listKeyIntent({ ...base, key: " " })).toEqual({ type: "toggle", position: 2 });
    expect(listKeyIntent({ ...base, key: "Escape" })).toEqual({ type: "none" });
    expect(listKeyIntent({ ...base, key: "a" })).toEqual({ type: "all" });
    expect(listKeyIntent({ ...base, key: "i" })).toEqual({ type: "invert" });
    expect(listKeyIntent({ ...base, key: "x" })).toEqual({ type: "exclude" });
    expect(listKeyIntent({ ...base, key: "Delete" })).toEqual({ type: "exclude" });
    expect(listKeyIntent({ ...base, key: "x", canExclude: false })).toBeNull();
    expect(listKeyIntent({ ...base, key: "a", ctrlKey: true })).toBeNull();
    expect(listKeyIntent({ ...base, key: "ArrowDown", altKey: true })).toEqual({
      type: "move",
      position: 2,
      direction: 1,
    });
    expect(listKeyIntent({ ...base, key: "ArrowUp", altKey: true })).toEqual({
      type: "move",
      position: 2,
      direction: -1,
    });
    expect(listKeyIntent({ ...base, key: "ArrowDown", altKey: true, reorderable: false })).toBeNull();
  });

  test("default insertion follows selection, then focus, and stays in range", () => {
    expect(defaultInsertionPosition([], -1, 0)).toBe(1);
    expect(defaultInsertionPosition([], 0, 3)).toBe(2);
    expect(defaultInsertionPosition([], 2, 3)).toBe(4);
    expect(defaultInsertionPosition([1, 3], 0, 5)).toBe(4);
    expect(defaultInsertionPosition([1, 5], 0, 5)).toBe(6);
  });
});

describe("reorder permutation and drag targets", () => {
  test("movePermutation returns the old positions in their new order", () => {
    expect(movePermutation(4, 1, 3)).toEqual([2, 3, 1, 4]);
    expect(movePermutation(4, 4, 2)).toEqual([1, 4, 2, 3]);
    expect(movePermutation(3, 2, 2)).toBeNull();
    expect(movePermutation(3, 0, 2)).toBeNull();
    expect(movePermutation(3, 2, 4)).toBeNull();
    expect(movePermutation(0, 1, 1)).toBeNull();
  });

  test("dragDropTarget labels the indicator relative to the dragged item", () => {
    expect(dragDropTarget(1, 3)).toEqual({ to: 3, side: "after" });
    expect(dragDropTarget(4, 2)).toEqual({ to: 2, side: "before" });
    expect(dragDropTarget(2, 2)).toEqual({ to: 2, side: null });
  });
});

describe("tool call and result pairing", () => {
  const items = [
    messageEvent(1, "run it"),
    toolCallEvent(2, "c1"),
    toolUpdateEvent(3, "c1"),
    toolCallEvent(4, "orphan-call"),
    toolUpdateEvent(5, "orphan-result"),
    toolCallEvent(6, undefined),
    toolUpdateEvent(7, "  "),
  ];

  test("only matching non-empty call_id pairs are linked", () => {
    const pairs = buildToolPairMap(items);
    expect(pairs.get(2)).toMatchObject({ role: "call", pairingId: "c1", pairedPositions: [3], hint: null });
    expect(pairs.get(3)).toMatchObject({ role: "result", pairingId: "c1", pairedPositions: [2], hint: null });
    expect(pairs.get(4)).toMatchObject({ role: "call", pairingId: "orphan-call", pairedPositions: [] });
    expect(pairs.get(4)?.hint).toContain("No matching tool_update");
    expect(pairs.get(5)?.hint).toContain("No matching tool_call");
    expect(pairs.get(6)).toMatchObject({ role: "call", pairingId: null, pairedPositions: [] });
    expect(pairs.get(6)?.hint).toContain("no call_id");
    expect(pairs.get(7)).toMatchObject({ role: "result", pairingId: null, pairedPositions: [] });
    expect(pairs.get(7)?.hint).toContain("no call_id");
    expect(pairs.get(1)).toEqual({ role: null, pairingId: null, pairedPositions: [], hint: null });
    expect(toolPairForPosition(items, 99).role).toBeNull();
  });

  test("selection expansion links pairs and never guesses missing ids", () => {
    expect(expandSelectionWithPairs(items, [2])).toEqual([2, 3]);
    expect(expandSelectionWithPairs(items, [3])).toEqual([2, 3]);
    expect(expandSelectionWithPairs(items, [4])).toEqual([4]);
    expect(expandSelectionWithPairs(items, [1, 6])).toEqual([1, 6]);
    expect(expandSelectionWithPairs(items, [2, 5])).toEqual([2, 3, 5]);
  });

  test("linked toggle selects and clears call/result pairs together", () => {
    expect(toggleSelectionWithPairs(items, [], 2, true)).toEqual([2, 3]);
    expect(toggleSelectionWithPairs(items, [2, 3], 2, true)).toEqual([]);
    expect(toggleSelectionWithPairs(items, [1, 2, 3, 5], 3, true)).toEqual([1, 5]);
    expect(toggleSelectionWithPairs(items, [2, 3], 2, false)).toEqual([3]);
    expect(toggleSelectionWithPairs(items, [1], 4, true)).toEqual([1, 4]);
  });

  test("repeated record-local tool ids are not paired across records", () => {
    const record = (index: number) => makeItem({
      kind: "record",
      index,
      value: {
        schema_version: 7,
        work_ref: `session/demo/${index}`,
        time: {},
        title: `Turn ${index}`,
        parts: [{ seq: 1, kind: "action", id: "shell-1", actor: "user", target: "Shell", status: "completed" }],
      },
    });
    const records = [record(1), record(2)];
    expect(expandSelectionWithPairs(records, [1])).toEqual([1]);
  });

  test("same call_id from different source revisions is not paired", () => {
    const mixed = [
      toolCallEvent(1, "c1", REV_A),
      { ...toolUpdateEvent(2, "c1", REV_B), source: "src-b" },
    ];
    expect(buildToolPairMap(mixed).get(1)?.pairedPositions).toEqual([]);
    expect(buildToolPairMap(mixed).get(1)?.hint).toContain("No matching tool_update");
    expect(buildToolPairMap(mixed).get(2)?.hint).toContain("No matching tool_call");
    expect(expandSelectionWithPairs(mixed, [1])).toEqual([1]);
  });

  test("multiple results with the same call_id all link to the call", () => {
    const many = [toolCallEvent(1, "dup"), toolUpdateEvent(2, "dup"), toolUpdateEvent(3, "dup")];
    expect(expandSelectionWithPairs(many, [1])).toEqual([1, 2, 3]);
  });
});

describe("visual fields and plain-text edits", () => {
  test("event message exposes text without metadata fields", () => {
    const item = messageEvent(1, "hello world");
    const fields = visualFields(item);
    expect(fields).toHaveLength(1);
    expect(fields[0]).toMatchObject({
      path: "/text",
      label: "Message text",
      text: "hello world",
      group: "message",
      maskable: true,
    });
    expect(defaultEditableField(fields)?.path).toBe("/text");
    expect(fieldTextAtPath(item, "/text")).toBe("hello world");
    expect(fieldTextAtPath(item, "/role")).toBeNull();
  });

  test("event tool calls, results, plans, and unknown payloads expose string leaves only", () => {
    const call = makeItem({
      index: 2,
      value: {
        kind: "tool_call",
        call_id: "c1",
        name: "Bash",
        input: { command: "ls -la", timeout: 5, cwd: null, env: { KEY: "value" } },
        status: "completed",
      },
    });
    const callFields = visualFields(call);
    expect(callFields.map((field) => field.path)).toEqual([
      "/input/command",
      "/input/env/KEY",
      "/name",
    ]);
    expect(callFields.find((field) => field.path === "/input/command")).toMatchObject({
      label: "Tool call input (command)",
      group: "tool-call",
      text: "ls -la",
    });
    expect(callFields.some((field) => field.path.includes("call_id") || field.path.includes("status"))).toBe(false);

    const result = makeItem({
      index: 3,
      value: { kind: "tool_update", call_id: "c1", status: "completed", output: "done" },
    });
    expect(visualFields(result)).toEqual([
      {
        path: "/output",
        label: "Tool result",
        text: "done",
        group: "tool-result",
        maskable: true,
      },
    ]);

    const plan = makeItem({ value: { kind: "plan", items: ["first", "second"] } });
    const planFields = visualFields(plan);
    expect(planFields.map((field) => field.path)).toEqual(["/items/0", "/items/1"]);
    expect(planFields[0].label).toContain("Plan item");
    expect(planFields[1].text).toBe("second");

    const unknown = makeItem({
      value: { kind: "unknown", event_kind: "x", payload: { "a/b": "slash", "c~d": "tilde", nested: ["v"] } },
    });
    const payloadFields = visualFields(unknown);
    expect(payloadFields.map((field) => field.path)).toEqual([
      "/payload/a~1b",
      "/payload/c~0d",
      "/payload/nested/0",
    ]);
    expect(resolveJsonPointer(unknown.value, "/payload/a~1b")).toBe("slash");
    expect(resolveJsonPointer(unknown.value, "/payload/c~0d")).toBe("tilde");
  });

  test("records expose title, cwd, message text and tool fields while protecting metadata", () => {
    const record = recordItem(1);
    const fields = visualFields(record);
    expect(fields.map((field) => field.path)).toEqual([
      "/title",
      "/cwd",
      "/parts/0/content/Text/content",
      "/parts/1/input/Text/content",
      "/parts/1/output/0/content/Json/stdout",
      "/parts/1/title",
    ]);
    expect(fields.find((field) => field.path === "/parts/0/content/Text/content")).toMatchObject({
      label: "Message text (user) · Part 1",
      text: "hello body",
      group: "message",
    });
    expect(fields.find((field) => field.path === "/parts/1/input/Text/content")).toMatchObject({
      label: "Tool call input · Part 2",
      text: "read a.rs",
      group: "tool-call",
    });
    expect(fields.find((field) => field.path === "/parts/1/output/0/content/Json/stdout")).toMatchObject({
      label: "Tool result · Part 2 (stdout)",
      text: "ok",
      group: "tool-result",
    });
    expect(fields.find((field) => field.path === "/cwd")?.label).toBe("Working directory");
    for (const forbidden of ["/schema_version", "/work_ref", "/session/path", "/time/started_at", "/status/outcome", "/parts/0/role", "/parts/0/seq", "/parts/1/id", "/parts/1/status", "/parts/1/exit_code"]) {
      expect(fields.some((field) => field.path === forbidden)).toBe(false);
    }
    expect(defaultEditableField(fields)?.path).toBe("/parts/0/content/Text/content");
  });

  test("replace and mask edits target 1-based display positions without JSON input", () => {
    expect(replaceFieldEdit(3, "/parts/0/content/Text/content", "new body")).toEqual({
      action: "replace",
      index: 3,
      path: "/parts/0/content/Text/content",
      value: "new body",
    });
    expect(maskFieldEdits(2, ["/text", "/text", "bad", "/cwd"])).toEqual([
      { action: "mask", index: 2, path: "/text" },
      { action: "mask", index: 2, path: "/cwd" },
    ]);
  });

  test("pluggable field actions receive only visually selected targets", () => {
    const item = recordItem(1);
    const fields = visualFields(item);
    const selected: StudioVisualField[] = fields.filter((field) =>
      field.path === "/title" || field.path === "/cwd",
    );
    expect(fieldActionTargets(selected, 4)).toEqual([
      { position: 4, path: "/title" },
      { position: 4, path: "/cwd" },
    ]);
    const action = {
      id: "redact",
      label: "Redact",
      supports: (field: StudioVisualField) => field.maskable,
      run: async (): Promise<StudioItems> => ({ revision: "x", items: [] }),
    };
    expect(fieldActionSupportsSelection(action, item, selected)).toBe(true);
    expect(fieldActionSupportsSelection(action, item, [])).toBe(false);
    const restricted = { ...action, supports: (field: StudioVisualField) => field.group === "message" };
    expect(fieldActionSupportsSelection(restricted, item, selected)).toBe(false);
    expect(fieldActionSupportsSelection(restricted, item, [selected[0]])).toBe(false);
    expect(fieldActionSupportsSelection(restricted, item, [fields[2]])).toBe(true);
  });
});

describe("internal clipboard and cross-session paste planning", () => {
  const targetItems = [
    messageEvent(1, "t1", REV_T),
    messageEvent(2, "t2", REV_T),
    messageEvent(3, "t3", REV_T),
  ].map((item, index) => ({ ...item, source: "session/target", index: index + 1 }));

  const sourceAItems = [
    messageEvent(1, "a1", REV_A),
    messageEvent(2, "a2", REV_A),
  ].map((item, index) => ({ ...item, source: "session/a", index: index + 1 }));

  const sourceBItems = [
    messageEvent(1, "b1", REV_B),
    messageEvent(2, "b2", REV_B),
    messageEvent(3, "b3", REV_B),
  ].map((item, index) => ({
    ...item,
    source: "session/b",
    revision: REV_B,
    index: index + 1,
    record_ref: undefined,
  }));

  test("clipboard entries keep original references and resolve revision positions", () => {
    const entries = collectClipboardEntries(REV_B, sourceBItems, [3, 1, 3, 0, 99]);
    expect(entries).toHaveLength(2);
    expect(entries[0]).toEqual({
      key: `${REV_B}:1`,
      provenance: {
        source: "session/b",
        revision: REV_B,
        index: 1,
        kind: "event",
        recordRef: null,
      },
      revision: REV_B,
      position: 1,
      revisionItemCount: 3,
      title: "b1",
    });
    expect(entries[1].position).toBe(3);
    expect(entries[1].provenance.index).toBe(3);
  });

  test("collectClipboardEntries preserves record_ref provenance when present", () => {
    const record = { ...recordItem(1, REV_A), record_ref: "session/demo/1/p2" } as StudioItem;
    const entries = collectClipboardEntries(REV_A, [record], [1]);
    expect(entries[0].provenance).toEqual({
      source: "src-a",
      revision: REV_A,
      index: 1,
      kind: "record",
      recordRef: "session/demo/1/p2",
    });
  });

  test("middle insertion composes before, cross-session runs, and after in order", () => {
    const clipA = collectClipboardEntries(REV_A, sourceAItems, [1, 2]);
    const clipB = collectClipboardEntries(REV_B, sourceBItems, [3, 1]);
    const entries = [...clipA, ...clipB];
    const result = planPaste({ targetRevision: REV_T, targetCount: 3, at: 2, entries });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.plan.insertedCount).toBe(4);
    expect(result.plan.at).toBe(2);
    expect(result.plan.steps).toEqual([
      { kind: "edit", key: "clip-2", revision: { kind: "literal", revision: REV_B }, indices: [1, 3] },
      { kind: "edit", key: "before", revision: { kind: "literal", revision: REV_T }, indices: [1] },
      { kind: "edit", key: "after", revision: { kind: "literal", revision: REV_T }, indices: [2, 3] },
      {
        kind: "compose",
        revisions: [
          { kind: "step", key: "before" },
          { kind: "literal", revision: REV_A },
          { kind: "step", key: "clip-2" },
          { kind: "step", key: "after" },
        ],
      },
    ]);
  });

  test("start, append, and empty target plans avoid unnecessary target edits", () => {
    const clip = collectClipboardEntries(REV_A, sourceAItems, [2]);
    const start = planPaste({ targetRevision: REV_T, targetCount: 3, at: 1, entries: clip });
    expect(start.ok).toBe(true);
    if (start.ok) {
      expect(start.plan.steps[0]).toEqual({
        kind: "edit",
        key: "clip-1",
        revision: { kind: "literal", revision: REV_A },
        indices: [2],
      });
      expect(start.plan.steps[1]).toEqual({
        kind: "compose",
        revisions: [
          { kind: "step", key: "clip-1" },
          { kind: "literal", revision: REV_T },
        ],
      });
    }
    const append = planPaste({ targetRevision: REV_T, targetCount: 3, at: 4, entries: clip });
    expect(append.ok).toBe(true);
    if (append.ok) {
      expect(append.plan.steps.map((step) => step.kind)).toEqual(["edit", "compose"]);
      expect(append.plan.steps[1]).toEqual({
        kind: "compose",
        revisions: [
          { kind: "literal", revision: REV_T },
          { kind: "step", key: "clip-1" },
        ],
      });
    }
    const empty = planPaste({ targetRevision: REV_T, targetCount: 0, at: 1, entries: clip });
    expect(empty.ok).toBe(true);
    if (empty.ok) {
      expect(empty.plan.steps).toEqual([
        { kind: "edit", key: "clip-1", revision: { kind: "literal", revision: REV_A }, indices: [2] },
        { kind: "compose", revisions: [{ kind: "step", key: "clip-1" }] },
      ]);
    }
  });

  test("duplicate entries are kept in order and repeated fragments are composed separately", () => {
    const clip = collectClipboardEntries(REV_B, sourceBItems, [2]);
    const entries = [clip[0], clip[0], clip[0]];
    const result = planPaste({ targetRevision: REV_T, targetCount: 0, at: 1, entries });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.plan.steps).toEqual([
      { kind: "edit", key: "clip-1", revision: { kind: "literal", revision: REV_B }, indices: [2] },
      { kind: "edit", key: "clip-2", revision: { kind: "literal", revision: REV_B }, indices: [2] },
      { kind: "edit", key: "clip-3", revision: { kind: "literal", revision: REV_B }, indices: [2] },
      {
        kind: "compose",
        revisions: [
          { kind: "step", key: "clip-1" },
          { kind: "step", key: "clip-2" },
          { kind: "step", key: "clip-3" },
        ],
      },
    ]);
    expect(pastedPositions(result.plan)).toEqual([1, 2, 3]);
  });

  test("invalid paste inputs are rejected before any request", () => {
    const clip = collectClipboardEntries(REV_A, sourceAItems, [1]);
    expect(planPaste({ targetRevision: REV_T, targetCount: 3, at: 2, entries: [] })).toEqual({
      ok: false,
      error: "Clipboard is empty. Copy items from a session pane first.",
    });
    const badAt = planPaste({ targetRevision: REV_T, targetCount: 3, at: 0, entries: clip });
    expect(badAt.ok).toBe(false);
    if (!badAt.ok) expect(badAt.error).toContain("between 1 and 4");
    const badHigh = planPaste({ targetRevision: REV_T, targetCount: 3, at: 5, entries: clip });
    expect(badHigh.ok).toBe(false);
    const badEntry = planPaste({
      targetRevision: REV_T,
      targetCount: 3,
      at: 1,
      entries: [{ ...clip[0], position: 4 }],
    });
    expect(badEntry.ok).toBe(false);
    const tooMany: StudioClipboardEntry[] = Array.from({ length: 129 }, (_, index) => ({
      key: `rev-${index}:1`,
      provenance: { source: `s${index}`, revision: `rev-${index}`, index: 1, kind: "event", recordRef: null },
      revision: `rev-${index}`,
      position: 1,
      revisionItemCount: 1,
      title: `item ${index}`,
    }));
    const tooLong = planPaste({ targetRevision: REV_T, targetCount: 0, at: 1, entries: tooMany });
    expect(tooLong.ok).toBe(false);
    if (!tooLong.ok) expect(tooLong.error).toContain("limit is 128");
    const oversizedIndices = planPaste({
      targetRevision: REV_T,
      targetCount: 10_002,
      at: 2,
      entries: clip,
    });
    expect(oversizedIndices.ok).toBe(false);
    if (!oversizedIndices.ok) expect(oversizedIndices.error).toContain("limit is 10000");
  });

  test("executePastePlan only issues keep/compose via the existing request contract", async () => {
    const clipA = collectClipboardEntries(REV_A, sourceAItems, [1, 2]);
    const clipB = collectClipboardEntries(REV_B, sourceBItems, [3, 1]);
    const result = planPaste({
      targetRevision: REV_T,
      targetCount: 3,
      at: 2,
      entries: [...clipA, ...clipB],
    });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const fake = makeFakeStudio({
      [REV_T]: targetItems,
      [REV_A]: sourceAItems,
      [REV_B]: sourceBItems,
    });
    const composed = await executePastePlan(fake.request, result.plan);
    expect(composed.items.map((item) => (item.value as { text: string }).text)).toEqual([
      "t1",
      "a1",
      "a2",
      "b1",
      "b3",
      "t2",
      "t3",
    ]);
    expect(composed.revision).toBe("compose-4");
    for (const request of fake.requests) {
      expect(["edit", "compose"]).toContain(request.op);
      if (request.op === "edit") {
        expect(Object.keys(request).sort()).toEqual(["edits", "op", "revision"]);
        expect(request.edits).toHaveLength(1);
        expect(request.edits[0].action).toBe("keep");
      } else {
        expect(Object.keys(request).sort()).toEqual(["op", "revisions"]);
      }
    }
    // Provenance of the pasted items keeps the original source/revision/index.
    expect(composed.items[1]).toMatchObject({ source: "session/a", revision: REV_A, index: 1 });
    expect(composed.items[3]).toMatchObject({ source: "session/b", revision: REV_B, index: 1 });
    expect(composed.items[4]).toMatchObject({ source: "session/b", revision: REV_B, index: 3 });
  });

  test("cut keeps original entries usable after a non-destructive exclusion", async () => {
    // Copy positions 2 and 3, then exclude them from the draft revision; the
    // source revision itself remains addressable for paste.
    const entries = collectClipboardEntries(REV_T, targetItems, [2, 3]);
    const excludedDraft = targetItems.filter((_, index) => index !== 1 && index !== 2);
    const trimmedRevision = REV_C;
    const result = planPaste({
      targetRevision: trimmedRevision,
      targetCount: excludedDraft.length,
      at: 1,
      entries,
    });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const fake = makeFakeStudio({
      [REV_T]: targetItems,
      [trimmedRevision]: excludedDraft,
    });
    const composed = await executePastePlan(fake.request, result.plan);
    expect(composed.items.map((item) => (item.value as { text: string }).text)).toEqual([
      "t2",
      "t3",
      "t1",
    ]);
    expect(composed.items[0]).toMatchObject({ source: "session/target", revision: REV_T, index: 2 });
    expect(targetItems).toHaveLength(3);
    expect(entries.map((entry) => entry.provenance.index)).toEqual([2, 3]);
  });

  test("non-ascending clipboard order is split into ordered single-item edits", () => {
    const base = collectClipboardEntries(REV_B, sourceBItems, [3, 1]);
    const entries = [base[1], base[0]];
    const result = planPaste({ targetRevision: REV_T, targetCount: 0, at: 1, entries });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(result.plan.steps).toEqual([
      { kind: "edit", key: "clip-1", revision: { kind: "literal", revision: REV_B }, indices: [3] },
      { kind: "edit", key: "clip-2", revision: { kind: "literal", revision: REV_B }, indices: [1] },
      {
        kind: "compose",
        revisions: [
          { kind: "step", key: "clip-1" },
          { kind: "step", key: "clip-2" },
        ],
      },
    ]);
  });

  test("paste execution failure aborts before compose and leaves revisions untouched", async () => {
    const clip = collectClipboardEntries(REV_B, sourceBItems, [1]);
    const result = planPaste({ targetRevision: REV_T, targetCount: 3, at: 2, entries: clip });
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const calls: StudioRequestPayload[] = [];
    const failing: StudioRequestFn = async (payload) => {
      calls.push(payload);
      throw new Error("view conflict");
    };
    await expect(executePastePlan(failing, result.plan)).rejects.toThrow("view conflict");
    expect(calls.some((payload) => payload.op === "compose")).toBe(false);
  });

  test("executePastePlan rejects malformed plans", async () => {
    const fake = makeFakeStudio({});
    await expect(
      executePastePlan(fake.request, {
        steps: [],
        insertedCount: 0,
        at: 1,
        targetRevision: REV_T,
      }),
    ).rejects.toThrow("malformed");
  });
});

describe("folded reading", () => {
  const items = [
    messageEvent(1, "question"),
    toolCallEvent(2, "c1"),
    toolUpdateEvent(3, "c1"),
    toolCallEvent(4, "missing"),
  ];
  const marks: StudioMark[] = [
    { index: 2, kind: "fold", label: "" },
    { index: 1, kind: "pin", label: "" },
  ];

  test("fold marks only affect reading state, not item bodies or positions", () => {
    const entries = buildReadingEntries(items, marks);
    expect(entries).toHaveLength(4);
    expect(entries.map((entry) => entry.roleLabel)).toEqual([
      "User message",
      "Tool call",
      "Tool result",
      "Tool call",
    ]);
    expect(entries[0]).toMatchObject({ folded: false, title: "question" });
    expect(entries[1]).toMatchObject({ folded: true, title: "Bash" });
    expect(entries[1].body).toContain("ls");
    expect(entries[1].pair.pairedPositions).toEqual([3]);
    expect(entries[2].pair.pairedPositions).toEqual([2]);
    expect(entries[3].pair.pairedPositions).toEqual([]);
    expect(entries[3].pair.hint).toContain("No matching tool_update");
    expect(entries[1].marks.map((mark) => mark.kind)).toEqual(["fold"]);
    const unfolded = buildReadingEntries(items, []);
    expect(unfolded.map((entry) => entry.body)).toEqual(entries.map((entry) => entry.body));
    expect(unfolded.every((entry) => !entry.folded)).toBe(true);
    expect(items[1].value).toMatchObject({ kind: "tool_call", call_id: "c1" });
  });

  test("local expansion overrides folds without changing saved marks", () => {
    expect(foldedPositions(marks)).toEqual([2]);
    expect(isFoldedPosition(2, marks)).toBe(true);
    expect(isFoldedPosition(2, marks, new Set([2]))).toBe(false);
    expect(isFoldedPosition(2, marks, [2])).toBe(false);
    expect(isFoldedPosition(2, marks, new Set([1]))).toBe(true);
    expect(isFoldedPosition(1, marks)).toBe(false);
    expect(marks[0]).toEqual({ index: 2, kind: "fold", label: "" });
  });
});

describe("readable version diffs", () => {
  test("added and removed items explain their side", () => {
    const added = explainDiffChanges([{ index: 2, before: null, after: rawItem(messageEvent(2, "new")) }]);
    expect(added[0]).toMatchObject({ kind: "added", index: 2 });
    expect(added[0].summary).toBe('Added "new" at #2.');
    expect(added[0].before).toBeNull();
    expect(added[0].after?.title).toBe("new");
    const removed = explainDiffChanges([{ index: 1, before: rawItem(messageEvent(1, "old")), after: null }]);
    expect(removed[0].kind).toBe("removed");
    expect(removed[0].summary).toBe('Removed "old" from #1.');
  });

  test("modified text lists only the changed field with a readable label", () => {
    const before = rawItem(messageEvent(1, "old text"));
    const after = rawItem(messageEvent(1, "new text"));
    const explained = explainDiffChanges([{ index: 1, before, after }]);
    expect(explained[0].kind).toBe("modified");
    expect(explained[0].fields).toEqual([
      {
        path: "/text",
        label: "Message text",
        before: '"old text"',
        after: '"new text"',
      },
    ]);
    expect(explained[0].summary).toContain("Message text changed from");
    expect(explained[0].summary).not.toContain("role");
  });

  test("masked fields and record part fields read clearly", () => {
    const beforeRecord = rawItem(recordItem(1));
    const masked = recordItem(1);
    const value = JSON.parse(JSON.stringify(masked.value)) as Record<string, unknown>;
    (value.parts as Array<{ content: { Text: { content: string } } }>)[0].content.Text.content = "[masked]";
    const afterRecord = rawItem({ ...masked, value });
    const explained = explainDiffChanges([{ index: 1, before: beforeRecord, after: afterRecord }]);
    const field = explained[0].fields.find((entry) => entry.path === "/parts/0/content/Text/content");
    expect(field).toEqual({
      path: "/parts/0/content/Text/content",
      label: "Message text (user) · Part 1",
      before: '"hello body"',
      after: "masked",
    });
    expect(explained[0].summary).toContain("Message text (user) · Part 1 was masked");
    expect(explained[0].fields).toHaveLength(1);
  });

  test("moved items are recognized across changed positions", () => {
    const a = rawItem(messageEvent(1, "a"));
    const b = rawItem(messageEvent(2, "b"));
    const c = rawItem(messageEvent(3, "c"));
    const changes: StudioDiffChange[] = [
      { index: 1, before: a, after: b },
      { index: 2, before: b, after: c },
      { index: 3, before: c, after: a },
    ];
    const explained = explainDiffChanges(changes);
    expect(explained.map((entry) => entry.kind)).toEqual(["moved", "moved", "moved"]);
    expect(explained.map((entry) => entry.summary)).toEqual([
      '"b" moved from #2 to #1.',
      '"c" moved from #3 to #2.',
      '"a" moved from #1 to #3.',
    ]);
  });

  test("replacement with different provenance still reports field changes", () => {
    const before = { ...rawItem(messageEvent(1, "same")), revision: REV_A, index: 1 };
    const after = { ...rawItem(messageEvent(1, "changed")), revision: REV_B, index: 9 };
    const explained = explainDiffChanges([{ index: 1, before, after }]);
    expect(explained[0].kind).toBe("modified");
    expect(explained[0].fields[0]?.path).toBe("/text");
    expect(explained[0].after?.sourceRef).toContain(REV_B.slice(0, 12));
  });
});
