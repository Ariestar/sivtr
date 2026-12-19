import { describe, expect, test } from "bun:test";
import {
  canonicalJson,
  expectationsEqual,
  orgEnableExpectation,
  orgPreviewExpectation,
  parseOrgEnableExpectation,
  parseOrgPreviewExpectation,
  parseReplicaListExpectation,
  parseReplicaPushExpectation,
  replicaListExpectation,
  replicaPushExpectation,
} from "../lib/studio-cloud-contract";
import {
  conflictCandidateSummary,
  conflictKeyLabel,
  describePolicyFields,
  driveStateCounts,
  driveStateInfo,
  formatConflictValue,
  frozenRevisionState,
  isFrozenPreviewCurrent,
  isNameCollisionCandidate,
  orgCommentLabel,
  policyDraftFromEffective,
  policyFieldSummary,
  policyFieldsFromDraft,
  sameOrgPreview,
} from "../lib/studio-cloud";

// The UI-facing module re-exports the contract helpers.
describe("drive state labels", () => {
  test("maps local, cloud, not synced, and conflict-adjacent states clearly", () => {
    expect(driveStateInfo("synced").label).toBe("Local + cloud");
    expect(driveStateInfo("synced").tone).toBe("verified");
    expect(driveStateInfo("local_only").short).toBe("Local");
    expect(driveStateInfo("not_uploaded").label).toBe("Not synced");
    expect(driveStateInfo("not_uploaded").tone).toBe("warn");
    expect(driveStateInfo("local_changes").label).toBe("Local changes");
    expect(driveStateInfo("remote_only").label).toBe("Cloud only");
    expect(driveStateInfo("missing_remote").tone).toBe("danger");
    expect(driveStateInfo("unexpected").label).toBe("Unknown");
  });

  test("summarizes non-zero drive counts in stable order", () => {
    const rows = driveStateCounts({
      not_uploaded: 2,
      synced: 1,
      local_only: 3,
      local_changes: 0,
    });
    expect(rows.map((row) => row.key)).toEqual(["synced", "local_only", "not_uploaded"]);
    expect(rows.map((row) => row.count)).toEqual([1, 3, 2]);
  });
});

describe("policy editing helpers", () => {
  const effective = {
    sync: "encrypted-cloud",
    placement: "keep",
    auto_sync: true,
    retention: "days:14",
    versioning: true,
    attachments: "strip",
    reasons: [],
  };

  test("round-trips an effective policy through the editable draft", () => {
    const draft = policyDraftFromEffective(effective);
    expect(draft.retentionMode).toBe("days");
    expect(draft.retentionDays).toBe("14");
    const { fields, error } = policyFieldsFromDraft(draft);
    expect(error).toBeNull();
    expect(fields).toEqual({
      sync: "encrypted-cloud",
      placement: "keep",
      auto_sync: true,
      versioning: true,
      attachments: "strip",
      retention: "days:14",
    });
  });

  test("validates retention day bounds and unknown modes", () => {
    const draft = policyDraftFromEffective({ ...effective, sync: "team:abc", placement: "nope", attachments: "weird" } as never);
    expect(draft.sync).toBe("encrypted-cloud");
    expect(draft.placement).toBe("keep");
    expect(draft.attachments).toBe("include");
    expect(policyFieldsFromDraft({ ...draft, retentionMode: "days", retentionDays: "0" }).error).toContain("between 1 and 36500");
    expect(policyFieldsFromDraft({ ...draft, retentionMode: "days", retentionDays: "36501" }).error).toContain("between 1 and 36500");
    expect(policyFieldsFromDraft({ ...draft, retentionMode: "days", retentionDays: "abc" }).fields).toBeNull();
    expect(policyFieldsFromDraft({ ...draft, retentionMode: "forever" }).fields?.retention).toBe("forever");
    expect(policyFieldsFromDraft({ ...draft, retentionMode: "keep" }).fields?.retention).toBe("keep");
  });

  test("describes policy fields without hiding overrides", () => {
    expect(policyFieldSummary(effective)).toContain("attachments strip");
    expect(policyFieldSummary(effective)).toContain("retention days:14");
    expect(describePolicyFields({ sync: "local-only", auto_sync: false })).toBe("sync local-only · auto-sync off");
    expect(describePolicyFields({})).toBe("no overrides");
  });
});

describe("frozen revision and preview helpers", () => {
  const row = {
    revision: "a".repeat(64),
    object: "replica/v1/opaque.enc",
    bytes: 120,
    local: true,
    item_count: 2,
    attachment_count: 0,
  };

  test("reports local-only versus local+cloud frozen draft state", () => {
    expect(frozenRevisionState([], row.revision)).toMatchObject({ inCloud: false, label: "Local only · not uploaded", tone: "warn" });
    expect(frozenRevisionState([row], row.revision)).toMatchObject({ inCloud: true, local: true, tone: "verified" });
    expect(frozenRevisionState([{ ...row, local: false }], row.revision)).toMatchObject({ inCloud: true, local: false });
    expect(frozenRevisionState([], null).label).toBe("No draft revision");
  });

  test("checks preview affinity to the exact draft revision", () => {
    expect(isFrozenPreviewCurrent({ revision: row.revision }, row.revision)).toBe(true);
    expect(isFrozenPreviewCurrent({ revision: row.revision }, "b".repeat(64))).toBe(false);
    expect(isFrozenPreviewCurrent(null, row.revision)).toBe(false);
  });

  test("builds exact push and pull expectations", () => {
    expect(replicaPushExpectation({
      revision: row.revision,
      status: "pending-confirmation",
      object: row.object,
      bytes: 120,
      package_bytes: 100,
      item_count: 2,
      attachment_count: 0,
      sources: ["claude/demo"],
    })).toEqual({
      revision: row.revision,
      object: row.object,
      bytes: 120,
      package_bytes: 100,
      item_count: 2,
      attachment_count: 0,
    });
    expect(parseReplicaPushExpectation({ revision: row.revision, object: row.object, bytes: 120 })).toBeNull();
    expect(replicaListExpectation(row)).toEqual({ revision: row.revision, object: row.object, bytes: 120 });
    expect(parseReplicaListExpectation([{ revision: row.revision, object: row.object, bytes: 120 }])).toHaveLength(1);
    expect(parseReplicaListExpectation([])).toBeNull();
    expect(orgEnableExpectation({ enabled: true, include_comments: false })).toEqual({ enabled: true, include_comments: false });
    expect(parseOrgEnableExpectation({ enabled: true, include_comments: false })).toEqual({ enabled: true, include_comments: false });
    expect(parseOrgEnableExpectation({ enabled: true })).toBeNull();
  });

  test("normalizes org preview expectations and compares regardless of key order", () => {
    const preview = {
      op: "replica_org_preview",
      preview: true as const,
      confirmed: false as const,
      writes: false as const,
      enabled: true,
      include_comments: false,
      instance_id: "instance-a",
      device_id: "device-a",
      remote: "file:///tmp/cloud",
      encrypted: true,
      scope: "organization",
      local_ops: { pending: 1, total: 2 },
      local_changes: [{ key: "view:work", action: "set" }],
      remote_ops: { loaded: 2, new: 1, ignored_private_comments: 3 },
      would_apply: [{ key: "view:other", action: "delete" }],
      would_apply_count: 1,
      conflicts: [{ key: "view:zzz", kind: "concurrent_update", effective: { action: "set" }, winner: null, candidates: [] }, { key: "view:aaa", kind: "concurrent_update", effective: { action: "set" }, winner: null, candidates: [] }],
      blocked: [{ key: "view:blocked", reason: "local-only", revisions: [] }],
      withheld: { comments: 3, local_only: 1 },
      revisions: { to_upload: ["b".repeat(64), "a".repeat(64)], present: [], to_download: [], missing_remote: [], blocked: [] },
      document: { would_write: true },
    };
    const expected = orgPreviewExpectation(preview);
    expect(expected.conflict_keys).toEqual(["view:aaa", "view:zzz"]);
    expect(expected.revisions.to_upload).toEqual(["a".repeat(64), "b".repeat(64)]);
    expect(expected.withheld).toEqual({ comments: 3, local_only: 1 });
    expect(parseOrgPreviewExpectation(expected)).toEqual(expected);
    expect(parseOrgPreviewExpectation({ ...expected, conflict_keys: "bad" })).toBeNull();
    expect(sameOrgPreview(expected, preview as never)).toBe(true);
    expect(expectationsEqual(expected, JSON.parse(JSON.stringify({ ...expected, remote: "other" })))).toBe(false);
    const reordered = {
      ...expected,
      local_ops: { total: expected.local_ops.total, pending: expected.local_ops.pending },
    };
    expect(expectationsEqual(expected, reordered)).toBe(true);
    expect(canonicalJson({ b: 1, a: [2, { d: 3, c: 4 }] })).toBe('{"a":[2,{"c":4,"d":3}],"b":1}');
  });
});

describe("conflict and privacy presentation", () => {
  test("labels conflict keys and candidate summaries", () => {
    expect(conflictKeyLabel("view:work")).toBe('View "work"');
    expect(conflictKeyLabel("checkpoint:cp1")).toBe('Checkpoint "cp1"');
    expect(conflictKeyLabel("collection_name:alpha")).toBe('Collection name "alpha"');
    expect(conflictKeyLabel(`mark:${"a".repeat(64)}:2:pin`)).toContain("Annotation pin · item 2");
    expect(conflictCandidateSummary({ op: "a:1", action: "set", value: { name: "work", head: 2, revisions: ["a", "b"] } })).toBe("Set · work");
    expect(conflictCandidateSummary({ op: "a:2", action: "set", value: { revision: "a".repeat(64), index: 1, kind: "comment", label: "n" } })).toBe("Set · comment: n");
    expect(conflictCandidateSummary({ op: "a:3", action: "delete" })).toBe("Delete");
    expect(conflictCandidateSummary({ action: "set", value: { session_id: "s1", state: "archived" } })).toContain("archived");
    expect(formatConflictValue(undefined)).toBe("(no value)");
    expect(isNameCollisionCandidate({ key: "collection:abc", action: "set", value: {} })).toBe(true);
    expect(isNameCollisionCandidate({ op: "a:1", action: "set", value: {} })).toBe(false);
  });

  test("states private comment default explicitly", () => {
    expect(orgCommentLabel(false, false)).toContain("off");
    expect(orgCommentLabel(true, false)).toBe("Private comments are not uploaded by default.");
    expect(orgCommentLabel(true, true)).toContain("opted in");
  });
});

test("ui module exposes policy draft helper", () => {
  expect(policyDraftFromEffective({
    sync: "local-only",
    placement: "pinned",
    auto_sync: false,
    retention: "forever",
    versioning: false,
    attachments: "include",
    reasons: [],
  }).retentionMode).toBe("forever");
});
