import { describe, expect, test } from "nsh/test";
import {
  attachmentKey,
  attachmentLabel,
  attachmentSourceOptions,
  clampPastePosition,
  composeQueueHasRevision,
  currentPastePosition,
  defaultMergeInsertAt,
  historyDetail,
  nextSourceChoice,
  resolveAttachmentSource,
  seedDraft,
  shortHash,
  validateContextBudget,
} from "./studio-workbench-state";
import type { StudioItem, StudioItems } from "../lib/studio";
import { base64ToBytes, bytesToBase64, sha256Hex } from "../lib/studio-protection";

const REV_A = "a".repeat(64);
const REV_B = "b".repeat(64);

function item(overrides: Partial<StudioItem> = {}): StudioItem {
  return {
    source: "src-a",
    revision: REV_A,
    index: 1,
    kind: "event",
    value: { kind: "message", text: "hello" },
    ...overrides,
  };
}

describe("studio draft seeding", () => {
  test("seeds independent drafts from the captured revision and saved view head", () => {
    const seed: StudioItems = { revision: REV_A, items: [item(), item({ index: 2 })] };
    const views = [
      { name: "branch-project-session", revision: REV_B },
      { name: "share-project-session", revision: REV_A },
    ];
    const branch = seedDraft("branch", "project/session", seed, views);
    expect(branch.name).toBe("branch-project-session");
    expect(branch.revision).toBe(REV_A);
    expect(branch.items.length).toBe(2);
    expect(branch.selected).toEqual([]);
    expect(branch.focus).toBe(0);
    expect(branch.expected).toBe(REV_B);
    expect(branch.saved).toBe(false);

    const share = seedDraft("share", "project/session", seed, views);
    expect(share.name).toBe("share-project-session");
    expect(share.expected).toBe(REV_A);
    expect(share.saved).toBe(true);

    const empty = seedDraft("cloud", "project/session", { revision: REV_A, items: [] }, []);
    expect(empty.focus).toBe(-1);
    expect(empty.expected).toBeNull();
    expect(empty.saved).toBe(false);
  });
});

describe("studio paste position and budget validation", () => {
  test("clamps paste insertion positions to the active draft range", () => {
    expect(clampPastePosition(0, 3)).toBe(1);
    expect(clampPastePosition(2, 3)).toBe(2);
    expect(clampPastePosition(99, 3)).toBe(4);
    expect(clampPastePosition(5, 0)).toBe(1);
  });

  test("derives the default insertion position from selection or focus", () => {
    expect(currentPastePosition([2], 0, 3, null)).toBe(3);
    expect(currentPastePosition([], 1, 3, null)).toBe(3);
    expect(currentPastePosition([], -1, 3, null)).toBe(1);
    expect(currentPastePosition([], 0, 3, 1)).toBe(1);
    expect(currentPastePosition([2], 0, 3, 99)).toBe(4);
  });

  test("accepts only whole token budgets between 1 and 1000000", () => {
    expect(validateContextBudget("8000")).toEqual({ ok: true, budget: 8000 });
    expect(validateContextBudget("1").ok).toBe(true);
    expect(validateContextBudget("1000000").ok).toBe(true);
    for (const invalid of ["", "0", "-1", "1.5", "1000001", "abc", "Infinity"]) {
      const result = validateContextBudget(invalid);
      expect(result.ok).toBe(false);
      if (!result.ok) {
        expect(result.error).toBe("Token budget must be a whole number between 1 and 1000000.");
      }
    }
  });
});

describe("studio attachment source resolution", () => {
  test("lists distinct sorted non-empty item sources", () => {
    const items = [
      item({ source: "zeta" }),
      item({ source: "alpha" }),
      item({ source: "" }),
      item({ source: "alpha" }),
    ];
    expect(attachmentSourceOptions(items)).toEqual(["alpha", "zeta"]);
  });

  test("requires an explicit source for multi-source drafts", () => {
    expect(resolveAttachmentSource([], "", "fallback")).toBe("fallback");
    expect(resolveAttachmentSource(["only"], "", "fallback")).toBe("only");
    expect(resolveAttachmentSource(["a", "b"], "", "fallback")).toBe("");
    expect(resolveAttachmentSource(["a", "b"], "b", "fallback")).toBe("b");
  });

  test("keeps or resets the source choice as the source set changes", () => {
    expect(nextSourceChoice([], "fallback", "b")).toBe("fallback");
    expect(nextSourceChoice(["only"], "fallback", "")).toBe("only");
    expect(nextSourceChoice(["a", "b"], "fallback", "b")).toBe("b");
    expect(nextSourceChoice(["a", "b"], "fallback", "")).toBe("");
    expect(nextSourceChoice(["a", "c"], "fallback", "b")).toBe("");
  });
});

describe("studio small helpers", () => {
  test("computes the default merge insertion position and history detail", () => {
    expect(defaultMergeInsertAt(0)).toBe("1");
    expect(defaultMergeInsertAt(4)).toBe("5");
    expect(defaultMergeInsertAt(-2)).toBe("1");
    expect(
      historyDetail({ revision: REV_A, op: "edit", note: "", count: 2, saved: null }),
    ).toBe("op=edit · count=2");
    expect(historyDetail({ revision: REV_A })).toBe("");
  });

  test("builds stable attachment keys and labels", () => {
    const entry = {
      source: "src-a",
      index: 2,
      hash: `${"c".repeat(64)}`,
      origin_revision: REV_A,
    };
    expect(attachmentKey(entry)).toBe(`src-a\u00002\u0000${entry.hash}\u0000${REV_A}`);
    expect(shortHash(entry.hash)).toBe("cccccccccccc…");
    expect(shortHash("short")).toBe("short");
    expect(attachmentLabel({ name: "report.pdf", hash: entry.hash })).toBe("report.pdf");
    expect(attachmentLabel({ name: null, hash: entry.hash })).toBe("attachment cccccccccccc…");
  });

  test("detects queued compose revisions", () => {
    const parts = [{ source: "s", revision: REV_A, itemCount: 1 }];
    expect(composeQueueHasRevision(parts, REV_A)).toBe(true);
    expect(composeQueueHasRevision(parts, REV_B)).toBe(false);
    expect(composeQueueHasRevision([], REV_A)).toBe(false);
  });

  test("hashes attachment bytes with local SHA-256 and round-trips base64", async () => {
    const bytes = new TextEncoder().encode("abc");
    expect(await sha256Hex(bytes)).toBe(
      "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    );
    const encoded = bytesToBase64(bytes);
    expect(encoded).toBe("YWJj");
    expect(Array.from(base64ToBytes(encoded))).toEqual([97, 98, 99]);
  });
});
