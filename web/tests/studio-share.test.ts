import { describe, expect, test } from "bun:test";
import {
  buildShareSnapshotCommand,
  projectedShareRecords,
  shareConfirmationKey,
  shareExpiryLabel,
  type ShareHandoffInput,
} from "../lib/studio-share";
import type { StudioDisclosure } from "../lib/studio";

const REVISION = "a".repeat(64);
const DIGEST = "b".repeat(64);

function input(overrides: Partial<ShareHandoffInput> = {}): ShareHandoffInput {
  return {
    revision: REVISION,
    digest: DIGEST,
    includeAttachments: true,
    expires: "7d",
    ...overrides,
  };
}

describe("share draft confirmation", () => {
  test("builds a digest-bound CLI handoff without raw JSON", () => {
    expect(buildShareSnapshotCommand(input())).toBe(
      `sivtr studio share_snapshot ${REVISION} --confirm --preview ${DIGEST} --expires 7d`,
    );
    expect(buildShareSnapshotCommand(input({ includeAttachments: false }))).toBe(
      `sivtr studio share_snapshot ${REVISION} --confirm --preview ${DIGEST} --expires 7d --no-attachments`,
    );
  });

  test("confirmation identity changes with revision, digest, attachments, or lifetime", () => {
    const base = shareConfirmationKey(input());
    expect(base).not.toBeNull();
    expect(shareConfirmationKey(input({ revision: "c".repeat(64) }))).not.toBe(base);
    expect(shareConfirmationKey(input({ digest: "d".repeat(64) }))).not.toBe(base);
    expect(shareConfirmationKey(input({ includeAttachments: false }))).not.toBe(base);
    expect(shareConfirmationKey(input({ expires: "1d" }))).not.toBe(base);
  });

  test("rejects malformed values instead of constructing a shell command", () => {
    for (const bad of [
      input({ revision: "abc" }),
      input({ digest: "not-a-digest" }),
      input({ expires: "7d; rm -rf /" }),
      input({ expires: "7" }),
      input({ revision: `${REVISION} --file x` }),
    ]) {
      expect(shareConfirmationKey(bad)).toBeNull();
      expect(() => buildShareSnapshotCommand(bad)).toThrow();
    }
    expect(shareExpiryLabel("7d")).toBe("7 days");
  });
});

describe("projected disclosure records", () => {
  test("renders messages, tool calls, and tool outputs for review", () => {
    const disclosure = {
      op: "disclose",
      revision: REVISION,
      digest: DIGEST,
      scope: "selection:terminal/studio-test",
      include_attachments: true,
      session: "studio-test",
      record_count: 2,
      attachment_count: 0,
      attachment_bytes: 0,
      record_bytes: 100,
      redactions: 1,
      warnings: [],
      records: [],
      attachments: [],
      export: {
        records: [
          {
            work_ref: "terminal/studio-test/1",
            title: "Question",
            parts: [
              {
                seq: 1,
                kind: "message",
                role: "user",
                content: { Text: { content: "hello reviewer" } },
              },
            ],
          },
          {
            work_ref: "terminal/studio-test/2",
            title: "Tool",
            parts: [
              {
                seq: 1,
                kind: "action",
                id: "p1",
                actor: "agent",
                target: { Tool: { name: "shell" } },
                input: { Text: { content: "echo ok" } },
                output: [{ content: { Text: { content: "ok" } }, start_line: null }],
                status: "completed",
              },
            ],
          },
        ],
        attachments: [],
      },
    } satisfies StudioDisclosure;
    const projected = projectedShareRecords(disclosure);
    expect(projected).toHaveLength(2);
    expect(projected[0]).toEqual({
      ref: "terminal/studio-test/1",
      title: "Question",
      parts: [{ label: "user", input: "hello reviewer", output: "" }],
    });
    expect(projected[1].parts[0].label).toBe("shell");
    expect(projected[1].parts[0].input).toBe("echo ok");
    expect(projected[1].parts[0].output).toBe("ok");
    expect(projectedShareRecords(null)).toEqual([]);
  });
});
