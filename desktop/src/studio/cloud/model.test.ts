import { describe, expect, test } from "nsh/test";
import type { StudioItem } from "../../lib/studio";
import type {
  CloudSessionStatus,
  DrivePullView,
  OrgPreviewView,
  ReplicaPushResponse,
} from "../../lib/studio-cloud";
import {
  blockedRows,
  canPullSession,
  frozenStaleMessage,
  itemPreviewText,
  keyActions,
  listSummary,
  orgPreviewDetails,
  orgStatusDetails,
  pullSummary,
  replicaEmptyMessage,
  revisionBlocks,
  sortDriveSessions,
  sourceList,
  uploadPlanDetails,
} from "./model";

const REV_A = "a".repeat(64);
const REV_B = "b".repeat(64);

describe("frozen preview helpers", () => {
  test("previews item text and truncates long projections", () => {
    expect(itemPreviewText({ source: "s", revision: REV_A, index: 1, kind: "event", value: "" }))
      .toBe("No text projection for this item.");
    const long = "x".repeat(1_500);
    const item: StudioItem = {
      source: "s",
      revision: REV_A,
      index: 2,
      kind: "event",
      value: { text: long },
    };
    const preview = itemPreviewText(item);
    expect(preview.endsWith("\n… [truncated]")).toBe(true);
    expect(preview.length).toBe(1_200 + "\n… [truncated]".length);
  });

  test("formats source lists", () => {
    expect(sourceList(["claude/a", "codex/b"])).toBe("claude/a, codex/b");
    expect(sourceList([])).toBe("—");
    expect(sourceList("single")).toBe("single");
    expect(sourceList(undefined)).toBe("—");
  });

  test("derives the stale draft banner only for mismatched previews or plans", () => {
    expect(frozenStaleMessage({ revision: REV_A }, null, REV_A)).toBeNull();
    expect(frozenStaleMessage({ revision: REV_A }, { revision: REV_A }, REV_A)).toBeNull();
    const previewStale = frozenStaleMessage({ revision: REV_A }, null, REV_B);
    expect(previewStale).toContain("revision preview belongs to");
    expect(previewStale).toContain("Preview the exact revision again");
    const planStale = frozenStaleMessage(null, { revision: REV_A }, REV_B);
    expect(planStale).toContain("upload plan belongs to");
    const bothStale = frozenStaleMessage({ revision: REV_A }, { revision: REV_A }, REV_B);
    expect(bothStale).toContain("revision preview belongs to");
  });

  test("explains replica list availability without faking a configured state", () => {
    expect(replicaEmptyMessage(false, null, null)).toContain("not configured");
    expect(replicaEmptyMessage(null, null, null)).toContain("Checking");
    expect(replicaEmptyMessage(true, null, null)).toContain("Loading");
    expect(replicaEmptyMessage(true, null, "boom")).toBeNull();
    expect(replicaEmptyMessage(true, [], null)).toContain("No frozen replicas");
    const row = {
      revision: REV_A,
      object: "replica/v1/a.enc",
      bytes: 10,
      local: true,
      item_count: 1,
      attachment_count: 0,
    };
    expect(replicaEmptyMessage(true, [row], null)).toBeNull();
  });

  test("builds upload plan details from the first pushed replica", () => {
    const response: ReplicaPushResponse = {
      op: "replica_push",
      remote: "file:///tmp/cloud",
      confirmed: false,
      encrypted: true,
      scope: "frozen",
      format: {},
      version: 1,
      results: [
        {
          revision: REV_A,
          status: "pending-confirmation",
          object: "replica/v1/a.enc",
          bytes: 2048,
          package_bytes: 1024,
          item_count: 3,
          attachment_count: 1,
          sources: ["claude/demo"],
        },
      ],
      uploaded: 0,
      present: 0,
    };
    const rows = uploadPlanDetails({ response });
    expect(rows.map((row) => row.label)).toEqual([
      "target remote",
      "object",
      "package bytes",
      "ciphertext bytes",
      "items",
      "attachments",
      "sources",
      "status",
    ]);
    expect(rows[0].value).toBe("file:///tmp/cloud");
    expect(rows[3].value).toBe("2.0 KB");
    expect(rows[6].value).toBe("claude/demo");
    expect(rows[7].value).toBe("pending-confirmation");
    expect(uploadPlanDetails({ response: { ...response, results: [] } })[1].value).toBe("unavailable");
  });
});

describe("drive session helpers", () => {
  function row(provider: string, sessionId: string, extra: Partial<CloudSessionStatus> = {}): CloudSessionStatus {
    return {
      canonical_id: `${provider}/${sessionId}`,
      provider,
      session_id: sessionId,
      local: true,
      offloaded: false,
      remote: false,
      state: "not_uploaded",
      policy: {
        sync: "encrypted-cloud",
        placement: "keep",
        auto_sync: true,
        retention: "keep",
        versioning: true,
        attachments: "include",
        reasons: [],
      },
      stored_revision: null,
      head: null,
      ...extra,
    };
  }

  test("sorts the active source first, then provider and session id", () => {
    const rows = [row("codex", "b"), row("claude", "z"), row("codex", "a")];
    expect(sortDriveSessions(rows, "claude/z").map((entry) => entry.canonical_id)).toEqual([
      "claude/z",
      "codex/a",
      "codex/b",
    ]);
    expect(sortDriveSessions(rows, "codex/a").map((entry) => entry.canonical_id)).toEqual([
      "codex/a",
      "claude/z",
      "codex/b",
    ]);
    expect(sortDriveSessions(rows, "other/source").map((entry) => entry.canonical_id)).toEqual([
      "claude/z",
      "codex/a",
      "codex/b",
    ]);
  });

  test("summarizes a pull result", () => {
    const result: DrivePullView = {
      mode: "auto",
      pull: { sessions_added: 2, records_added: 5, conflicts: ["x"] },
      requested: ["a/b"],
      restored_offloaded: [],
      heads_updated: 3,
      skipped: [{ canonical_id: "c/d", provider: "c", session_id: "d", reason: "local" }],
    };
    expect(pullSummary(result)).toBe(
      "added 2 session(s), 5 record(s), heads updated 3, skipped 1, conflicts 1",
    );
  });

  test("only allows a pull for configured, remote, non-synced, non-local-only sessions", () => {
    const base = row("claude", "one", { remote: true, state: "remote_only" });
    expect(canPullSession(true, base)).toBe(true);
    expect(canPullSession(false, base)).toBe(false);
    expect(canPullSession(true, { ...base, remote: false })).toBe(false);
    expect(canPullSession(true, { ...base, state: "synced" })).toBe(false);
    expect(
      canPullSession(true, { ...base, policy: { ...base.policy, sync: "local-only" } }),
    ).toBe(false);
  });
});

describe("organization summary helpers", () => {
  test("formats lists with limits and revision labels", () => {
    expect(listSummary([])).toBe("none");
    expect(listSummary([REV_A])).toBe("aaaaaaaaaaaa");
    expect(listSummary([REV_A, REV_B, REV_A, REV_B, REV_A, REV_B, REV_A], 2))
      .toBe("aaaaaaaaaaaa, bbbbbbbbbbbb (+5 more)");
    expect(keyActions([])).toBe("none");
    expect(keyActions([{ key: "view:work", action: "set" }])).toBe("view:work (set)");
    expect(blockedRows([{ key: "view:a", reason: "local-only", revisions: [] }]))
      .toBe("view:a: local-only");
    expect(revisionBlocks([{ revision: REV_A, reason: "missing" }])).toBe("aaaaaaaaaaaa: missing");
  });

  test("builds the organization preview details with safety counts", () => {
    const preview: OrgPreviewView = {
      op: "replica_org_preview",
      preview: true,
      confirmed: false,
      writes: false,
      enabled: false,
      include_comments: false,
      instance_id: "instance-a",
      device_id: "device-a",
      remote: "file:///tmp/cloud",
      encrypted: true,
      scope: "organization",
      local_ops: { pending: 1, total: 2 },
      local_changes: [{ key: "view:work", action: "set" }],
      remote_ops: { loaded: 4, new: 1, ignored_private_comments: 2 },
      would_apply: [{ key: "view:other", action: "delete" }],
      would_apply_count: 1,
      conflicts: [],
      blocked: [{ key: "view:blocked", reason: "local-only", revisions: [] }],
      withheld: { comments: 3, local_only: 1 },
      revisions: {
        to_upload: [REV_A],
        present: [],
        to_download: [REV_B],
        missing_remote: [],
        blocked: [{ revision: REV_B, reason: "missing remote" }],
      },
      document: { would_write: true },
    };
    const rows = orgPreviewDetails(preview);
    const byLabel = new Map(rows.map((row) => [row.label, row.value]));
    expect(byLabel.get("ignored private comments")).toBe("2");
    expect(byLabel.get("blocked")).toBe("view:blocked: local-only");
    expect(byLabel.get("withheld comments / local-only")).toBe("3 / 1");
    expect(byLabel.get("revisions to upload")).toBe("aaaaaaaaaaaa");
    expect(byLabel.get("revision upload blocks")).toBe("bbbbbbbbbbbb: missing remote");
    expect(byLabel.get("document would write")).toBe("yes");
  });

  test("summarizes organization status with absent instance and timestamps", () => {
    const rows = orgStatusDetails({
      remote: "file:///tmp/cloud",
      device_id: "device-a",
      remote_objects: 3,
      instance_id: null,
      local_ops: 4,
      pending_local: 1,
      last_push_at: null,
      last_pull_at: "2026-12-19T00:00:00Z",
      counts: { views: 2 },
    });
    const byLabel = new Map(rows.map((row) => [row.label, row.value]));
    expect(byLabel.get("instance")).toBe("not created yet");
    expect(byLabel.get("last push")).toBe("—");
    expect(byLabel.get("last pull")).toBe("2026-12-19T00:00:00Z");
    expect(byLabel.get("local ops / pending")).toBe("4 / 1");
  });
});
