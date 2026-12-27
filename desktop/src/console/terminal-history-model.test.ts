import { expect, test } from "nsh/test";
import {
  TERMINAL_HISTORY_PAGE_SIZE,
  parseTerminalHistoryResponse,
  terminalHistoryCapturedAt,
  terminalHistorySearchRequest,
  terminalHistorySelection,
  terminalHistorySourceLabel,
} from "./terminal-history-model";

function hit(overrides: Record<string, unknown> = {}) {
  return {
    ref: "thread/thread-a@v1/turn-1",
    thread_id: "thread-a",
    thread_title: "Shell A",
    version_id: "v1",
    turn_id: "turn-1",
    position: 2,
    title: "cargo test --workspace",
    snippet: "failure in search\nsecond line",
    provenance: {
      source_kind: "terminal",
      source_id: "session-1",
      started_at: "2026-12-01T10:12:00Z",
    },
    ...overrides,
  };
}

test("terminal search request always pins source_kind terminal and trims query", () => {
  expect(terminalHistorySearchRequest({ query: "  cargo test  ", offset: 20 })).toEqual({
    op: "thread_search",
    query: "cargo test",
    source_kind: "terminal",
    offset: 20,
    limit: TERMINAL_HISTORY_PAGE_SIZE,
  });
  expect(terminalHistorySearchRequest({ query: "   " })).toEqual({
    op: "thread_search",
    source_kind: "terminal",
    offset: 0,
    limit: TERMINAL_HISTORY_PAGE_SIZE,
  });
  expect(terminalHistorySearchRequest({ offset: -5, limit: 9999 })).toEqual({
    op: "thread_search",
    source_kind: "terminal",
    offset: 0,
    limit: 200,
  });
});

test("parsing keeps terminal hits, dedupes identity and drops malformed turns", () => {
  const page = parseTerminalHistoryResponse({
    query: "failure",
    total: 3,
    offset: 0,
    limit: 20,
    hits: [
      hit(),
      // Same Turn identity with a conflicting ref/title must not create a duplicate.
      hit({ ref: "thread/other@v9/turn-9", title: "duplicate", position: 9 }),
      // Non-terminal turns never belong on this screen.
      hit({
        thread_id: "thread-agent",
        version_id: "v2",
        turn_id: "turn-2",
        provenance: { source_kind: "agent", provider: "codex" },
      }),
      // Missing Version or Turn identity is dropped instead of invented.
      hit({ thread_id: "thread-b", version_id: "", turn_id: "turn-3" }),
      hit({ thread_id: "thread-b", version_id: "v1", turn_id: "" }),
    ],
  });
  expect(page.total).toBe(3);
  expect(page.hasMore).toBe(true);
  expect(page.hits).toHaveLength(1);
  const parsed = page.hits[0];
  expect(parsed.reference).toBe("thread/thread-a@v1/turn-1");
  expect(parsed.key).toBe("thread-a@v1:turn-1");
  expect(parsed.threadId).toBe("thread-a");
  expect(parsed.threadTitle).toBe("Shell A");
  expect(parsed.versionId).toBe("v1");
  expect(parsed.turnId).toBe("turn-1");
  expect(parsed.position).toBe(2);
  expect(parsed.command).toBe("cargo test --workspace");
  expect(parsed.snippet).toBe("failure in search second line");
  expect(parsed.provenance.sourceKind).toBe("terminal");
  expect(parsed.provenance.sourceId).toBe("session-1");
  expect(terminalHistoryCapturedAt(parsed)).toBe("2026-12-01T10:12:00Z");
  expect(terminalHistorySourceLabel(parsed)).toBe("session-1");
});

test("parsing tolerates an empty or incomplete response", () => {
  const empty = parseTerminalHistoryResponse(null);
  expect(empty.total).toBe(0);
  expect(empty.offset).toBe(0);
  expect(empty.limit).toBe(TERMINAL_HISTORY_PAGE_SIZE);
  expect(empty.hits).toEqual([]);
  expect(empty.hasMore).toBe(false);

  const complete = parseTerminalHistoryResponse({
    total: 1,
    offset: 0,
    limit: 20,
    hits: [hit({ snippet: "cargo test --workspace" })],
  });
  expect(complete.hasMore).toBe(false);
  // The snippet repeats the command, so the row only needs the command line.
  expect(complete.hits[0].snippet).toBe("");
});

test("selection keeps the shared pinned Turn identity and command preview", () => {
  const parsed = parseTerminalHistoryResponse({ total: 1, hits: [hit()] }).hits[0];
  const selected = terminalHistorySelection(parsed);
  expect(selected.key).toBe("thread-a@v1:turn-1");
  expect(selected.threadId).toBe("thread-a");
  expect(selected.threadTitle).toBe("Shell A");
  expect(selected.versionId).toBe("v1");
  expect(selected.turnId).toBe("turn-1");
  expect(selected.number).toBe(2);
  expect(selected.preview).toBe("cargo test --workspace");

  const unknownPosition = parseTerminalHistoryResponse({
    total: 1,
    hits: [hit({ position: undefined, title: "", snippet: "output only" })],
  }).hits[0];
  const fallback = terminalHistorySelection(unknownPosition);
  expect(fallback.number).toBe(undefined);
  expect(fallback.preview).toBe("output only");
});
