import { expect, open, test } from "nsh/test";
import type { OrgPreviewView } from "../../lib/studio-cloud";

const REV = "a".repeat(64);

type CloudRequest = Record<string, unknown>;

function backendModules(handler: (request: CloudRequest) => unknown) {
  return {
    "sivtr-native": {
      "Backend.request": (requestJson: string) => {
        const outer = JSON.parse(requestJson) as {
          StudioCloud?: { request?: unknown };
          Studio?: { request?: unknown };
        };
        const request = outer.StudioCloud?.request ?? outer.Studio?.request;
        if (request && typeof request === "object") {
          return JSON.stringify(handler(request as CloudRequest));
        }
        throw new Error(`unexpected daemon request: ${requestJson}`);
      },
    },
  };
}

function driveStatus(configured: boolean) {
  return {
    cloud: {
      configured,
      remote: configured ? "file:///tmp/cloud" : null,
      generation: configured ? 2 : null,
      created_at: configured ? "2026-12-19T00:00:00Z" : null,
      device_id: configured ? "device-a" : null,
    },
    sessions: configured
      ? [
          {
            canonical_id: "claude/demo",
            provider: "claude",
            session_id: "demo",
            local: true,
            offloaded: false,
            remote: true,
            state: "synced",
            policy: {
              sync: "encrypted-cloud",
              placement: "keep",
              auto_sync: true,
              retention: "keep",
              versioning: true,
              attachments: "include",
              reasons: [],
            },
            stored_revision: 3,
            head: REV,
          },
        ]
      : [],
    counts: configured ? { synced: 1 } : {},
  };
}

function replicaList(replicas: unknown[]) {
  return {
    op: "replica_list",
    remote: "file:///tmp/cloud",
    encrypted: true,
    scope: "frozen",
    replicas,
    count: replicas.length,
    bytes: 2048,
    truncated: false,
  };
}

function replicaPushResponse(status: "pending-confirmation" | "uploaded") {
  return {
    op: "replica_push",
    remote: "file:///tmp/cloud",
    confirmed: status !== "pending-confirmation",
    encrypted: true,
    scope: "frozen",
    format: {},
    version: 1,
    results: [
      {
        revision: REV,
        status,
        object: "replica/v1/opaque.enc",
        bytes: 2048,
        package_bytes: 1024,
        item_count: 1,
        attachment_count: 0,
        sources: ["claude/demo"],
      },
    ],
    uploaded: status === "uploaded" ? 1 : 0,
    present: 0,
  };
}

function orgStatus(overrides: Record<string, unknown> = {}) {
  return {
    op: "replica_org_status",
    enabled: true,
    include_comments: false,
    instance_id: "instance-a",
    device_id: "device-a",
    remote: "file:///tmp/cloud",
    encrypted: true,
    scope: "organization",
    prefix: "org/v1",
    remote_objects: 3,
    local_ops: 2,
    pending_local: 1,
    counts: { views: 1 },
    withheld: { comments: 1, local_only: 0 },
    blocked: [],
    conflicts: [],
    last_push_at: null,
    last_pull_at: null,
    ...overrides,
  };
}

test("frozen draft preview, upload plan, and confirmed upload keep exact preview binding", async () => {
  const requests: CloudRequest[] = [];
  const app = await open("./panel-test-app.tsx", {
    width: 1280,
    height: 4200,
    modules: backendModules((request) => {
      requests.push(request);
      if (request.op === "drive_status") return driveStatus(true);
      if (request.op === "replica_list") {
        return replicaList([
          {
            revision: REV,
            object: "replica/v1/opaque.enc",
            bytes: 2048,
            local: true,
            item_count: 1,
            attachment_count: 0,
          },
        ]);
      }
      if (request.op === "replica_org_status") return orgStatus({ enabled: false });
      if (request.op === "show") {
        return {
          revision: REV,
          items: [
            {
              source: "claude/demo",
              revision: REV,
              index: 1,
              kind: "event",
              value: { title: "First item", text: "hello preview" },
            },
          ],
        };
      }
      if (request.op === "replica_push") {
        return replicaPushResponse(request.confirm === true ? "uploaded" : "pending-confirmation");
      }
      throw new Error(`unexpected op ${String(request.op)}`);
    }),
  });

  await app.waitFor("text:Cloud drive");
  await app.waitFor("text:Configured");
  await app.waitFor("text:Frozen Cloud draft");
  expect(app.texts()).toContain("file:///tmp/cloud");
  await app.waitFor("text:Local + cloud");

  await app.press("text:Preview exact frozen revision");
  await app.waitFor("text:First item");
  expect(app.texts()).toContain("Current draft revision");
  await app.press("text:Preview upload plan");
  await app.waitFor("text:Upload plan preview");
  await app.press("text:Upload frozen revision…");
  await app.waitFor("text:Upload this frozen revision?");
  expect(app.texts().join(" ")).toContain("Nothing else is uploaded");
  await app.press("text:Upload replica");
  await app.waitFor(
    "text:Frozen revision aaaaaaaaaaaa is in cloud storage (uploaded). Uploaded 1, already present 0.",
  );
  const confirmed = requests.filter((entry) => entry.op === "replica_push" && entry.confirm === true);
  expect(confirmed).toHaveLength(1);
  expect(confirmed[0].revisions).toEqual([REV]);
});

test("unconfigured cloud never reports fake success and disables upload planning", async () => {
  const requests: CloudRequest[] = [];
  const app = await open("./panel-test-app.tsx", {
    width: 1280,
    height: 4200,
    modules: backendModules((request) => {
      requests.push(request);
      if (request.op === "drive_status") return driveStatus(false);
      throw new Error(`unexpected op ${String(request.op)}`);
    }),
  });

  await app.waitFor("text:Cloud drive");
  await app.waitFor("text:Not configured");
  await app.waitFor("text:Frozen Cloud draft");
  await app.waitFor("text:Organization sync");
  const text = app.texts().join("\n");
  expect(text).toContain("No action below reports a fake success.");
  expect(text).toContain("uploads and pulls are disabled");
  expect(text).toContain("organization sync cannot be previewed or toggled");
  await expect(app.press("text:Preview upload plan")).rejects.toMatchObject({
    code: "ERR_NSH_TEST_DISABLED",
  });
  expect(requests.some((entry) => entry.op === "replica_list")).toBe(false);
  expect(requests.some((entry) => entry.op === "replica_org_status")).toBe(false);
});

test("session drive policy save and version restore require explicit confirmations", async () => {
  const requests: CloudRequest[] = [];
  const app = await open("./panel-test-app.tsx", {
    width: 1280,
    height: 4200,
    modules: backendModules((request) => {
      requests.push(request);
      if (request.op === "drive_status") return driveStatus(true);
      if (request.op === "replica_list") return replicaList([]);
      if (request.op === "replica_org_status") return orgStatus({ enabled: false });
      if (request.op === "drive_policy") {
        return {
          canonical_id: "claude/demo",
          provider: "claude",
          session_id: "demo",
          local: true,
          offloaded: false,
          stored: null,
          revision: 4,
          policy: {
            sync: "encrypted-cloud",
            placement: "keep",
            auto_sync: true,
            retention: "keep",
            versioning: true,
            attachments: "include",
            reasons: [],
          },
        };
      }
      if (request.op === "drive_policy_set") {
        return {
          canonical_id: "claude/demo",
          provider: "claude",
          session_id: "demo",
          stored: request.policy,
          revision: 5,
          policy: {
            sync: "encrypted-cloud",
            placement: "keep",
            auto_sync: true,
            retention: "keep",
            versioning: true,
            attachments: "include",
            reasons: [],
          },
        };
      }
      if (request.op === "drive_versions") {
        return {
          canonical_id: "claude/demo",
          provider: "claude",
          session_id: "demo",
          head: REV,
          remote_current: REV,
          cas_head: REV,
          versions: [
            {
              canonical_id: "claude/demo",
              content_hash: REV,
              provider: "claude",
              session_id: "demo",
              generation: 2,
              device_id: "device-a",
              saved_at: "2026-12-19T00:00:00Z",
              record_count: 4,
              bytes: 512,
            },
          ],
        };
      }
      if (request.op === "drive_restore_version") {
        return {
          canonical_id: "claude/demo-branch",
          provider: "claude",
          session_id: "demo-branch",
          content_hash: REV,
          parent_canonical_id: "claude/demo",
        };
      }
      throw new Error(`unexpected op ${String(request.op)}`);
    }),
  });

  await app.waitFor("text:Cloud drive");
  await app.waitFor("text:Session cloud drive");
  await app.press("text:Policy");
  await app.waitFor("text:Policy · claude/demo");
  expect(app.texts()).toContain("expected revision 4");
  await app.press("text:Review policy change…");
  await app.waitFor("text:Change this session's cloud policy?");
  await app.press("text:Save policy");
  await app.waitFor(
    "text:Saved policy revision 5 for claude/demo: encrypted-cloud · keep · auto on · versioning on · attachments include · retention keep.",
  );
  const policySet = requests.find((entry) => entry.op === "drive_policy_set");
  expect(policySet?.expected).toBe(4);
  expect(policySet?.policy).toEqual({
    sync: "encrypted-cloud",
    placement: "keep",
    auto_sync: true,
    versioning: true,
    attachments: "include",
    retention: "keep",
  });

  await app.press("text:History");
  await app.waitFor("text:Cloud history · claude/demo");
  await app.press("text:Restore selected as local-only branch…");
  await app.waitFor("text:Restore this version as a local-only branch?");
  await app.press("text:Restore local-only branch");
  await app.waitFor(
    "text:Restored aaaaaaaaaaaa as a new local-only branch session claude/demo-branch.",
  );
  const restore = requests.find((entry) => entry.op === "drive_restore_version");
  expect(restore?.session).toBe("claude/demo");
  expect(restore?.version).toBe(REV);
  expect(restore?.expected).toBe(REV);
  expect(app.texts()).toContain("Open branch");
});

test("organization sync opt-in defaults comments off and warns on explicit opt-in", async () => {
  const requests: CloudRequest[] = [];
  let enabled = false;
  let includeComments = false;
  const app = await open("./panel-test-app.tsx", {
    width: 1280,
    height: 4200,
    modules: backendModules((request) => {
      requests.push(request);
      if (request.op === "drive_status") return driveStatus(true);
      if (request.op === "replica_list") return replicaList([]);
      if (request.op === "replica_org_status") {
        return orgStatus({ enabled, include_comments: includeComments });
      }
      if (request.op === "replica_org_enable") {
        if (request.confirm !== true) {
          return {
            op: "replica_org_enable",
            confirmed: false,
            enabled,
            include_comments: includeComments,
            requested: { enabled: request.enabled, include_comments: request.include_comments },
            would_change: true,
          };
        }
        enabled = request.enabled === true;
        includeComments = request.include_comments === true;
        return {
          op: "replica_org_enable",
          confirmed: true,
          enabled,
          include_comments: request.include_comments === true,
          instance_id: "instance-a",
          changed: true,
          encrypted: true,
          scope: "organization",
        };
      }
      throw new Error(`unexpected op ${String(request.op)}`);
    }),
  });

  await app.waitFor("text:Organization sync");
  await app.waitFor("text:Disabled");
  await app.waitFor("text:Comments local");
  await app.press("text:Enable organization sync…");
  await app.waitFor("text:Enable organization sync?");
  expect(app.texts().join(" ")).toContain("Private comments are not uploaded by default");
  await app.press("text:Cancel");
  expect(
    requests.some((entry) => entry.op === "replica_org_enable" && entry.confirm === true),
  ).toBe(false);

  await app.press("label:Also upload private comments (off by default)");
  await app.press("text:Enable organization sync…");
  await app.waitFor("text:Enable organization sync?");
  expect(app.texts().join(" ")).toContain(
    "Private comments are opted in for organization sync and may be uploaded after you confirm.",
  );
  await app.press("text:Enable organization sync");
  await app.waitFor("text:Organization sync enabled. Private comments: included (opt-in).");
  await app.waitFor("text:Comments opted in");
  const enable = requests.find(
    (entry) => entry.op === "replica_org_enable" && entry.confirm === true,
  );
  expect(enable?.enabled).toBe(true);
  expect(enable?.include_comments).toBe(true);
  expect(
    requests.some((entry) => entry.op === "replica_org_enable" && entry.confirm !== true),
  ).toBe(true);
});

test("organization preview push, conflict resolution and collection rename use fresh checks", async () => {
  const requests: CloudRequest[] = [];
  const viewConflict = {
    key: "view:work",
    kind: "concurrent_update",
    effective: { action: "set", value: { name: "work" } },
    winner: null,
    candidates: [{ op: "instance:1", action: "set", value: { name: "work" } }],
  };
  const collectionConflict = {
    key: "collection_name:alpha",
    kind: "name_collision",
    effective: { action: "set", value: { name: "alpha" } },
    winner: null,
    candidates: [
      {
        key: "collection:abc",
        id: "abc",
        name: "alpha",
        action: "set",
        value: { id: "abc", name: "alpha", rules: [] },
      },
    ],
  };
  let conflicts: unknown[] = [viewConflict, collectionConflict];
  const previewView: OrgPreviewView = {
    op: "replica_org_preview",
    preview: true,
    confirmed: false,
    writes: false,
    enabled: true,
    include_comments: false,
    instance_id: "instance-a",
    device_id: "device-a",
    remote: "file:///tmp/cloud",
    encrypted: true,
    scope: "organization",
    local_ops: { pending: 1, total: 2 },
    local_changes: [{ key: "view:work", action: "set" }],
    remote_ops: { loaded: 2, new: 1, ignored_private_comments: 1 },
    would_apply: [{ key: "view:other", action: "set" }],
    would_apply_count: 1,
    conflicts: [],
    blocked: [],
    withheld: { comments: 1, local_only: 0 },
    revisions: { to_upload: [], present: [], to_download: [], missing_remote: [], blocked: [] },
    document: { would_write: true },
  };

  const app = await open("./panel-test-app.tsx", {
    width: 1280,
    height: 4200,
    modules: backendModules((request) => {
      requests.push(request);
      if (request.op === "drive_status") return driveStatus(true);
      if (request.op === "replica_list") return replicaList([]);
      if (request.op === "replica_org_status") {
        return orgStatus({ enabled: true, conflicts, count: conflicts.length });
      }
      if (request.op === "replica_org_preview") return previewView;
      if (request.op === "replica_org_push") {
        return {
          op: "replica_org_push",
          preview: false,
          confirmed: true,
          writes: true,
          enabled: true,
          include_comments: false,
          instance_id: "instance-a",
          device_id: "device-a",
          remote: "file:///tmp/cloud",
          encrypted: true,
          scope: "organization",
          local_ops: { created: 1, total: 2 },
          remote_ops: { loaded: 2, new: 1, ignored_private_comments: 1 },
          merged: { keys: 1, applied: 1, conflicts: conflicts.length },
          counts: { views: 1 },
          withheld: { comments: 1, local_only: 0 },
          blocked: [],
          conflicts,
          revisions: { uploaded: 0, present: 0, pulled: 0, missing_remote: [], blocked: [] },
          objects: { remote: 2, written: 1, unchanged: false },
        };
      }
      if (request.op === "replica_org_resolve") {
        if (request.choose === "instance:1") {
          conflicts = [collectionConflict];
          return {
            op: "replica_org_resolve",
            key: "view:work",
            resolved: true,
            action: "set",
            applied: 1,
            effective: { action: "set", value: { name: "work" } },
            conflicts,
          };
        }
        conflicts = [];
        return {
          op: "replica_org_resolve",
          key: "collection:abc",
          resolved: true,
          action: "set",
          applied: 1,
          effective: { action: "set", value: { id: "abc", name: "beta" } },
          conflicts,
        };
      }
      throw new Error(`unexpected op ${String(request.op)}`);
    }),
  });

  await app.waitFor("text:Organization sync");
  await app.waitFor("text:Enabled");
  await app.waitFor("text:2 conflict(s)");
  await app.press("text:Preview");
  await app.waitFor("text:Preview only · not written");
  await app.press("text:Confirm push & merge…");
  await app.waitFor("text:Push and merge organization sync?");
  await app.press("text:Confirm push and merge");
  await app.waitFor(
    "text:Organization push finished: local ops created 1, remote ops new 1, merged applied 1, conflicts 2, revisions uploaded 0, pulled 0, object written 1.",
  );

  await app.press("text:Choose this candidate…");
  await app.waitFor("text:Resolve conflict with this candidate?");
  await app.press("text:Choose candidate");
  await app.waitFor("text:Resolved view:work with set; 1 conflict(s) remain.");

  await app.press("text:Rename this collection…");
  await app.waitFor("text:Rename this collection?");
  expect(app.value("label:New collection name")).toBe("alpha");
  await app.clear("label:New collection name");
  await app.type("label:New collection name", "beta");
  expect(app.value("label:New collection name")).toBe("beta");
  await app.press("text:Rename this collection");
  await app.waitFor("text:Resolved collection:abc with set; 0 conflict(s) remain.");
  const resolveSet = requests.find(
    (entry) =>
      entry.op === "replica_org_resolve"
      && entry.action === "set"
      && entry.key === "collection:abc",
  );
  expect(resolveSet).toBeDefined();
  expect(resolveSet?.value).toEqual({ id: "abc", name: "beta" });
});
