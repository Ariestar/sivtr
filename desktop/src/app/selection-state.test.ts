import { expect, test } from "nsh/test";
import {
  clearReferenceHandoff,
  clearSelection,
  deselectTurn,
  handoffSelectionTo,
  isReferenceHandoff,
  referenceHandoff,
  selectTurn,
  selectTurns,
  selectedTurns,
  type SelectedTurn,
} from "./selection-state";

function selected(
  threadId: string,
  versionId: string,
  turnId: string,
  preview = turnId,
): SelectedTurn {
  return {
    key: `${threadId}@${versionId}:${turnId}`,
    threadId,
    threadTitle: threadId,
    versionId,
    turnId,
    preview,
  };
}

function reset(): void {
  selectedTurns.set([]);
  clearReferenceHandoff();
}

test("handoffSelectionTo marks the exact selection for one destination Thread", () => {
  reset();
  const item = selected("thread-a", "v1", "turn-1");
  selectTurn(item);
  expect(isReferenceHandoff("thread-a")).toBe(false);
  expect(handoffSelectionTo(" thread-a ")).toBe(true);
  expect(referenceHandoff()).toEqual({ threadId: "thread-a", keys: [item.key] });
  expect(isReferenceHandoff("thread-a")).toBe(true);
  expect(isReferenceHandoff("thread-b")).toBe(false);
  expect(isReferenceHandoff("thread-a", [selected("thread-a", "v2", "turn-1")])).toBe(false);
  reset();
});

test("handoff intent requires a non-empty selection and target", () => {
  reset();
  expect(handoffSelectionTo("thread-a")).toBe(false);
  expect(referenceHandoff()).toBeNull();
  selectTurn(selected("thread-a", "v1", "turn-1"));
  expect(handoffSelectionTo("   ")).toBe(false);
  expect(referenceHandoff()).toBeNull();
  reset();
});

test("selection changes and clearing drop the pending handoff intent", () => {
  reset();
  const first = selected("thread-a", "v1", "turn-1");
  const second = selected("thread-a", "v1", "turn-2");
  selectTurns([first, second]);
  expect(handoffSelectionTo("thread-a")).toBe(true);
  expect(isReferenceHandoff("thread-a")).toBe(true);

  selectTurn(selected("thread-b", "v2", "turn-3"));
  expect(isReferenceHandoff("thread-a")).toBe(false);

  clearSelection();
  selectTurns([first, second]);
  expect(handoffSelectionTo("thread-a")).toBe(true);
  deselectTurn(first.key);
  expect(referenceHandoff()).toBeNull();
  clearSelection();
});
