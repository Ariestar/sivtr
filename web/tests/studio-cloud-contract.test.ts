import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { NextRequest } from "next/server";
import { handleStudioCloudPost } from "../lib/studio-cloud-route";
import { middleware } from "../middleware";
import {
  orgPreviewExpectation,
  replicaListExpectation,
  replicaPushExpectation,
} from "../lib/studio-cloud-contract";

type Handler = (request: Record<string, unknown>) => unknown;
let requests: Record<string, unknown>[] = [];
let responder: Handler = () => {
  throw new Error("unexpected daemon request");
};

async function fakeDaemon(request: Record<string, unknown>) {
  requests.push(request);
  return responder(request);
}

const cloudRoute = {
  POST: (request: Request) => handleStudioCloudPost(request, fakeDaemon),
};

const REV_A = "a".repeat(64);
const REV_B = "b".repeat(64);
const REV_C = "c".repeat(64);

function cloudPost(body: unknown, headers: Record<string, string> = {}): Request {
  return new Request("http://localhost/api/studio/cloud", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      origin: "http://localhost",
      host: "localhost",
      ...headers,
    },
    body: JSON.stringify(body),
  });
}

function statusReport(configured = true) {
  return {
    cloud: {
      configured,
      remote: configured ? "file:///tmp/cloud" : null,
      generation: configured ? 1 : null,
      created_at: null,
      device_id: configured ? "device-a" : null,
    },
    sessions: [],
    counts: {},
  };
}

function preview(overrides: Record<string, unknown> = {}) {
  return {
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
    local_ops: { pending: 1, total: 1 },
    local_changes: [{ key: "view:work", action: "set" }],
    remote_ops: { loaded: 0, new: 0, ignored_private_comments: 1 },
    would_apply: [],
    would_apply_count: 0,
    conflicts: [],
    blocked: [],
    withheld: { comments: 1, local_only: 0 },
    revisions: {
      to_upload: [REV_A],
      present: [],
      to_download: [],
      missing_remote: [],
      blocked: [],
    },
    document: { would_write: true },
    ...overrides,
  };
}

function pushPlan(overrides: Record<string, unknown> = {}) {
  return {
    op: "replica_push",
    remote: "file:///tmp/cloud",
    confirmed: false,
    encrypted: true,
    scope: "revision",
    format: "sivtr.portable.session",
    version: 1,
    results: [
      {
        revision: REV_A,
        status: "pending-confirmation",
        object: "replica/v1/opaque.enc",
        bytes: 120,
        package_bytes: 100,
        item_count: 2,
        attachment_count: 0,
        sources: ["claude/demo"],
      },
    ],
    uploaded: 0,
    present: 0,
    ...overrides,
  };
}

beforeEach(() => {
  requests = [];
  responder = () => {
    throw new Error("unexpected daemon request");
  };
});

afterEach(() => {
  delete process.env.SIVTR_WEB_TENANTS;
});

describe("restricted cloud bridge access", () => {
  test("middleware strips forged cloud bridge headers and sets trusted tenant auth", () => {
    delete process.env.SIVTR_WEB_TENANTS;
    const stripped = middleware(
      new NextRequest("http://studio.example/api/studio/cloud", {
        headers: {
          host: "studio.example",
          "x-sivtr-tenant-auth": "1",
          "x-sivtr-home": "/tmp/forged",
        },
      }),
    );
    expect(stripped.headers.get("x-middleware-request-x-sivtr-tenant-auth")).toBeNull();
    expect(stripped.headers.get("x-middleware-request-x-sivtr-home")).toBeNull();

    process.env.SIVTR_WEB_TENANTS = JSON.stringify({ "token-a": "/tmp/tenant-a" });
    const denied = middleware(
      new NextRequest("http://studio.example/api/studio/cloud", {
        headers: { host: "studio.example", "x-sivtr-tenant-auth": "1" },
      }),
    );
    expect(denied.status).toBe(401);
    const trusted = middleware(
      new NextRequest("http://studio.example/api/studio/cloud", {
        headers: {
          host: "studio.example",
          authorization: "Bearer token-a",
          "x-sivtr-tenant-auth": "forged",
          "x-sivtr-home": "/tmp/forged",
        },
      }),
    );
    expect(trusted.status).toBe(200);
    expect(trusted.headers.get("x-middleware-request-x-sivtr-tenant-auth")).toBe("1");
    expect(trusted.headers.get("x-middleware-request-x-sivtr-home")).toBe("/tmp/tenant-a");
  });

  test("requires same-origin JSON and rejects untrusted remote hosts", async () => {
    const cases: [Request, number][] = [
      [cloudPost({ op: "drive_status" }, { origin: "" }), 403],
      [cloudPost({ op: "drive_status" }, { origin: "https://evil.example" }), 403],
      [
        new Request("http://localhost/api/studio/cloud", {
          method: "POST",
          headers: { "content-type": "text/plain", origin: "http://localhost", host: "localhost" },
          body: "{}",
        }),
        415,
      ],
      [cloudPost({ op: "drive_status" }, { host: "192.168.1.20" }), 403],
      [cloudPost({ op: "drive_status" }, { host: "192.168.1.20:4320", origin: "http://192.168.1.20:4320" }), 403],
      [
        cloudPost(
          { op: "drive_status" },
          {
            host: "192.168.1.20:4320",
            origin: "http://192.168.1.20:4320",
            "x-sivtr-tenant-auth": "1",
            "x-sivtr-home": "/tmp/tenant",
          },
        ),
        403,
      ],
    ];
    for (const [request, status] of cases) {
      const response = await cloudRoute.POST(request);
      expect(response.status).toBe(status);
    }
    expect(requests).toHaveLength(0);
  });

  test("accepts remote access only through configured tenant auth", async () => {
    {
      process.env.SIVTR_WEB_TENANTS = JSON.stringify({ "token-a": "/tmp/tenant-a" });
      responder = () => statusReport();
      const response = await cloudRoute.POST(
        cloudPost(
          { op: "drive_status" },
          {
            host: "studio.example:4320",
            origin: "http://studio.example:4320",
            "x-sivtr-tenant-auth": "1",
            "x-sivtr-home": "/tmp/tenant-a",
          },
        ),
      );
      expect(response.status).toBe(200);
      expect(requests).toEqual([{ op: "drive_status" }]);
      const wrongHome = await cloudRoute.POST(
        cloudPost(
          { op: "drive_status" },
          {
            host: "studio.example:4320",
            origin: "http://studio.example:4320",
            "x-sivtr-tenant-auth": "1",
            "x-sivtr-home": "/tmp/tenant-b",
          },
        ),
      );
      expect(wrongHome.status).toBe(403);
    }
  });
});

describe("cloud bridge allowlist and validation", () => {
  test("rejects network, GC, arbitrary fields, and unconfirmed mutations without daemon calls", async () => {
    const bodies = [
      { op: "drive_gc", apply: true },
      { op: "drive_retention", apply: true },
      { op: "drive_offload", session: "claude/demo" },
      { op: "drive_restore", session: "claude/demo" },
      { op: "drive_push", mode: "all" },
      { op: "replica_snapshot", revision: REV_A },
      { op: "replica_restore", snapshot: REV_A, apply: true },
      { op: "replica_org_push", expected: {}, confirm: false },
      { op: "drive_status", remote: "s3://evil" },
      { op: "drive_status", url: "http://evil" },
      { op: "drive_status", key_file: "/etc/passwd" },
      { op: "drive_policy_set", session: "claude/demo", expected: 0, policy: { sync: "encrypted-cloud" } },
      { op: "drive_policy_set", session: "claude/demo", expected: 0, policy: { sync: "team:evil" }, confirm: true },
      { op: "drive_policy_set", session: "claude/demo", expected: 0, policy: { remote: "s3://evil" }, confirm: true },
      { op: "drive_pull", confirm: true },
      { op: "drive_pull", sessions: [], confirm: true },
      { op: "drive_pull", sessions: ["claude/demo"] },
      { op: "drive_restore_version", session: "claude/demo", version: REV_A, expected: "0" },
      { op: "replica_push", revision: "not-a-hash", confirm: false },
      { op: "replica_push", revision: REV_A, confirm: false, expected: {} },
      { op: "replica_pull", revisions: [REV_A] },
      { op: "replica_org_preview", direction: "push" },
      { op: "replica_org_preview", command: "rm -rf /" },
      { op: "replica_org_enable", enabled: true },
      { op: "replica_org_resolve", key: "view:work", choose: "a:1", confirm: false },
    ];
    for (const body of bodies) {
      const response = await cloudRoute.POST(cloudPost(body));
      expect(response.status, JSON.stringify(body)).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });

  test("forwards read operations and rejects public/invalid response shapes", async () => {
    responder = () => statusReport();
    const status = await cloudRoute.POST(cloudPost({ op: "drive_status" }));
    expect(status.status).toBe(200);
    expect(requests).toEqual([{ op: "drive_status" }]);

    responder = () => ({ op: "replica_list", remote: "file:///tmp/cloud", replicas: [], count: 0 });
    const list = await cloudRoute.POST(cloudPost({ op: "replica_list" }));
    expect(list.status).toBe(200);
    expect(requests[1]).toEqual({ op: "replica_list" });

    responder = () => ({ op: "replica_org_preview", preview: true, writes: false, enabled: true });
    const previewResponse = await cloudRoute.POST(cloudPost({ op: "replica_org_preview", direction: "pull" }));
    expect(previewResponse.status).toBe(200);
    expect(requests[2]).toEqual({ op: "replica_org_preview", direction: "pull" });

    responder = () => ["not", "an", "object"];
    const malformed = await cloudRoute.POST(cloudPost({ op: "replica_status" }));
    expect(malformed.status).toBe(502);
  });
});

describe("policy CAS and version head checks", () => {
  test("rejects a stale policy revision before writing", async () => {
    responder = () => ({
      canonical_id: "00000000-0000-4000-8000-000000000000",
      provider: "claude",
      session_id: "demo",
      stored: null,
      revision: 2,
      policy: {},
    });
    const response = await cloudRoute.POST(
      cloudPost({
        op: "drive_policy_set",
        session: "claude/demo",
        expected: 1,
        policy: { sync: "local-only" },
        confirm: true,
      }),
    );
    expect(response.status).toBe(409);
    expect(requests).toEqual([{ op: "drive_policy", session: "claude/demo" }]);
  });

  test("forwards an allowlisted policy change with its expected revision", async () => {
    responder = (request) => {
      if (request.op === "drive_policy") {
        return {
          canonical_id: "00000000-0000-4000-8000-000000000000",
          provider: "claude",
          session_id: "demo",
          stored: null,
          revision: 1,
          policy: { sync: "encrypted-cloud", reasons: [] },
        };
      }
      return {
        canonical_id: "00000000-0000-4000-8000-000000000000",
        provider: "claude",
        session_id: "demo",
        stored: { sync: "local-only" },
        revision: 2,
        policy: { sync: "local-only", reasons: [] },
      };
    };
    const response = await cloudRoute.POST(
      cloudPost({
        op: "drive_policy_set",
        session: "claude/demo",
        expected: 1,
        policy: { sync: "local-only", placement: "keep", auto_sync: false, versioning: false, attachments: "strip", retention: "days:30" },
        confirm: true,
      }),
    );
    expect(response.status).toBe(200);
    expect(requests).toEqual([
      { op: "drive_policy", session: "claude/demo" },
      {
        op: "drive_policy_set",
        session: "claude/demo",
        expected: 1,
        policy: { sync: "local-only", placement: "keep", auto_sync: false, versioning: false, attachments: "strip", retention: "days:30" },
      },
    ]);
  });

  test("rejects a stale version head or a version missing from history before restore", async () => {
    const session = "00000000-0000-4000-8000-000000000000";
    responder = () => ({
      canonical_id: session,
      provider: "claude",
      session_id: "demo",
      head: REV_A,
      remote_current: REV_B,
      cas_head: REV_B,
      versions: [{ content_hash: REV_B }],
    });
    const stale = await cloudRoute.POST(
      cloudPost({ op: "drive_restore_version", session, version: REV_A, expected: REV_A, confirm: true }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toHaveLength(1);

    requests = [];
    const missing = await cloudRoute.POST(
      cloudPost({ op: "drive_restore_version", session, version: REV_A, expected: REV_B, confirm: true }),
    );
    expect(missing.status).toBe(409);
    expect(requests).toHaveLength(1);

    requests = [];
    responder = (request) => {
      if (request.op === "drive_versions") {
        return {
          canonical_id: session,
          provider: "claude",
          session_id: "demo",
          head: REV_A,
          remote_current: REV_B,
          cas_head: REV_B,
          versions: [{ content_hash: REV_A }],
        };
      }
      return {
        canonical_id: "11111111-1111-4111-8111-111111111111",
        provider: "claude",
        session_id: "branch",
        content_hash: REV_A,
        parent_canonical_id: session,
      };
    };
    const restored = await cloudRoute.POST(
      cloudPost({ op: "drive_restore_version", session, version: REV_A, expected: REV_B, confirm: true }),
    );
    expect(restored.status).toBe(200);
    expect(requests).toEqual([
      { op: "drive_versions", session },
      { op: "drive_restore_version", session, version: REV_A, expected: REV_B },
    ]);
  });

  test("pulls only explicitly named sessions", async () => {
    responder = () => ({
      mode: "auto",
      pull: { sessions_added: 1, records_added: 2, conflicts: [] },
      requested: ["claude/demo"],
      restored_offloaded: [],
      heads_updated: 1,
      skipped: [],
    });
    const response = await cloudRoute.POST(
      cloudPost({ op: "drive_pull", sessions: ["claude/demo"], confirm: true }),
    );
    expect(response.status).toBe(200);
    expect(requests).toEqual([{ op: "drive_pull", mode: "auto", sessions: ["claude/demo"] }]);
  });
});

describe("frozen replica preview and pull binding", () => {
  test("previews an upload plan without confirm and rejects a changed plan before upload", async () => {
    responder = () => pushPlan();
    const planResponse = await cloudRoute.POST(
      cloudPost({ op: "replica_push", revision: REV_A, confirm: false }),
    );
    expect(planResponse.status).toBe(200);
    expect(requests).toEqual([{ op: "replica_push", revisions: [REV_A], confirm: false }]);
    const plan = await planResponse.json();
    const expected = replicaPushExpectation(plan.results[0]);

    requests = [];
    responder = () => pushPlan({ results: [{ ...pushPlan().results[0], bytes: 999 }] });
    const stale = await cloudRoute.POST(
      cloudPost({ op: "replica_push", revision: REV_A, confirm: true, expected }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_push", revisions: [REV_A], confirm: false }]);

    requests = [];
    responder = (request) => {
      if (request.confirm === true) {
        return {
          ...pushPlan(),
          confirmed: true,
          uploaded: 1,
          results: [{ ...pushPlan().results[0], status: "uploaded" }],
        };
      }
      return pushPlan();
    };
    const uploaded = await cloudRoute.POST(
      cloudPost({ op: "replica_push", revision: REV_A, confirm: true, expected }),
    );
    expect(uploaded.status).toBe(200);
    expect(requests).toEqual([
      { op: "replica_push", revisions: [REV_A], confirm: false },
      { op: "replica_push", revisions: [REV_A], confirm: true },
    ]);
  });

  test("pulling a frozen replica requires matching remote listing metadata", async () => {
    const row = { revision: REV_A, object: "replica/v1/opaque.enc", bytes: 120, local: false, item_count: 2, attachment_count: 0 };
    const expected = [replicaListExpectation(row)];
    responder = () => ({ op: "replica_list", remote: "file:///tmp/cloud", replicas: [{ ...row, bytes: 121 }] });
    const stale = await cloudRoute.POST(
      cloudPost({ op: "replica_pull", revisions: [REV_A], expected, confirm: true }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_list" }]);

    requests = [];
    responder = (request) => {
      if (request.op === "replica_list") {
        return { op: "replica_list", remote: "file:///tmp/cloud", replicas: [row] };
      }
      return {
        op: "replica_pull",
        remote: "file:///tmp/cloud",
        encrypted: true,
        scope: "revision",
        results: [{ revision: REV_A, status: "imported", item_count: 2, attachment_count: 0 }],
        imported: 1,
        already_local: 0,
      };
    };
    const pulled = await cloudRoute.POST(
      cloudPost({ op: "replica_pull", revisions: [REV_A], expected, confirm: true }),
    );
    expect(pulled.status).toBe(200);
    expect(requests).toEqual([{ op: "replica_list" }, { op: "replica_pull", revisions: [REV_A] }]);
  });
});

describe("organization sync confirmations and conflict resolution", () => {
  test("enable defaults include_comments to false and verifies current settings", async () => {
    responder = (request) => {
      if (request.confirm === false) {
        return {
          op: "replica_org_enable",
          confirmed: false,
          enabled: false,
          include_comments: false,
          requested: { enabled: true, include_comments: false },
          would_change: true,
        };
      }
      return {
        op: "replica_org_enable",
        confirmed: true,
        enabled: true,
        include_comments: false,
        instance_id: "instance-a",
        changed: true,
        encrypted: true,
        scope: "organization",
      };
    };
    const stale = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_enable",
        enabled: true,
        expected: { enabled: false, include_comments: true },
        confirm: true,
      }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toEqual([
      { op: "replica_org_enable", enabled: true, include_comments: false, confirm: false },
    ]);

    requests = [];
    const enabled = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_enable",
        enabled: true,
        expected: { enabled: false, include_comments: false },
        confirm: true,
      }),
    );
    expect(enabled.status).toBe(200);
    expect(requests).toEqual([
      { op: "replica_org_enable", enabled: true, include_comments: false, confirm: false },
      { op: "replica_org_enable", enabled: true, include_comments: false, confirm: true },
    ]);
  });

  test("organization push verifies a fresh preview and withholding", async () => {
    const expected = orgPreviewExpectation(preview() as never);
    responder = () => preview({ remote_ops: { loaded: 1, new: 1, ignored_private_comments: 1 } });
    const stale = await cloudRoute.POST(
      cloudPost({ op: "replica_org_push", expected, confirm: true }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_preview", direction: "push" }]);

    requests = [];
    responder = (request) => {
      if (request.op === "replica_org_preview") return preview();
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
        local_ops: { created: 1, total: 1 },
        remote_ops: { loaded: 0, new: 0, ignored_private_comments: 1 },
        merged: { keys: 1, applied: 0, conflicts: 0 },
        counts: {},
        withheld: { comments: 1, local_only: 0 },
        blocked: [],
        conflicts: [],
        revisions: { uploaded: 1, present: 0, pulled: 0, missing_remote: [], blocked: [] },
        objects: { remote: 1, written: 1, unchanged: false },
      };
    };
    const pushed = await cloudRoute.POST(
      cloudPost({ op: "replica_org_push", expected, confirm: true }),
    );
    expect(pushed.status).toBe(200);
    expect(requests).toEqual([
      { op: "replica_org_preview", direction: "push" },
      { op: "replica_org_push", confirm: true },
    ]);
  });

  test("organization sync stays disabled-aware and pull validates its own preview", async () => {
    const expected = orgPreviewExpectation(preview({ enabled: false }) as never);
    responder = () => preview({ enabled: false });
    const disabled = await cloudRoute.POST(
      cloudPost({ op: "replica_org_pull", expected, confirm: true }),
    );
    expect(disabled.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_preview", direction: "pull" }]);
  });

  test("conflict resolution requires explicit confirmation and present candidates", async () => {
    responder = () => ({
      op: "replica_org_status",
      enabled: true,
      include_comments: false,
      conflicts: [
        {
          key: "view:work",
          kind: "concurrent_update",
          effective: { action: "set", value: {} },
          winner: "a:2",
          candidates: [{ op: "a:2", action: "set", value: {} }],
        },
      ],
    });
    const stale = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: "view:work", choose: "b:9", confirm: true }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_status" }]);

    requests = [];
    responder = (request) => {
      if (request.op === "replica_org_status") {
        return {
          op: "replica_org_status",
          enabled: true,
          include_comments: false,
          conflicts: [
            {
              key: "view:work",
              kind: "concurrent_update",
              effective: { action: "set", value: {} },
              winner: "a:2",
              candidates: [{ op: "a:2", action: "set", value: {} }],
            },
          ],
        };
      }
      return {
        op: "replica_org_resolve",
        key: "view:work",
        resolved: true,
        action: "set",
        applied: 1,
        effective: { action: "set", value: {} },
        conflicts: [],
      };
    };
    const resolved = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: "view:work", choose: "a:2", confirm: true }),
    );
    expect(resolved.status).toBe(200);
    expect(requests).toEqual([
      { op: "replica_org_status" },
      { op: "replica_org_resolve", key: "view:work", choose: "a:2" },
    ]);

    requests = [];
    const both = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: "view:work", choose: "a:2", action: "delete", confirm: true }),
    );
    expect(both.status).toBe(400);
    expect(requests).toHaveLength(0);

    requests = [];
    responder = () => ({
      op: "replica_org_status",
      enabled: true,
      include_comments: false,
      conflicts: [],
    });
    const collection = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_resolve",
        key: "collection:00000000-0000-4000-8000-000000000001",
        action: "set",
        value: { id: "00000000-0000-4000-8000-000000000001", name: "A", description: "", rules: [] },
        confirm: true,
      }),
    );
    expect(collection.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_status" }]);
  });

  test("surfaces daemon errors without pretending success", async () => {
    responder = () => {
      throw new Error("cloud sync is not configured; configure a remote with `sivtr sync init`");
    };
    const response = await cloudRoute.POST(cloudPost({ op: "replica_org_status" }));
    expect(response.status).toBe(500);
    const body = await response.json();
    expect(body.error).toContain("not configured");
  });
});

describe("organization resolution authorization", () => {
  const conflict = {
    key: "view:work",
    kind: "concurrent_update",
    effective: { action: "set", value: {} },
    winner: "a:2",
    candidates: [{ op: "a:2", action: "set", value: {} }],
  };

  test("rejects disabled sync, conflict-free arbitrary writes, and stale candidates before resolving", async () => {
    responder = (request) => {
      if (request.op === "replica_org_status") {
        return { op: "replica_org_status", enabled: false, include_comments: false, conflicts: [conflict] };
      }
      throw new Error("unexpected resolve call");
    };
    const disabled = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: "view:work", choose: "a:2", confirm: true }),
    );
    expect(disabled.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_status" }]);

    requests = [];
    responder = () => ({ op: "replica_org_status", enabled: true, include_comments: false, conflicts: [] });
    for (const body of [
      { op: "replica_org_resolve", key: "view:work", action: "set", value: { id: "x" }, confirm: true },
      { op: "replica_org_resolve", key: "view:work", action: "delete", confirm: true },
      { op: "replica_org_resolve", key: "view:work", choose: "a:2", confirm: true },
      { op: "replica_org_resolve", key: "view:work", choose: "delete", confirm: true },
    ]) {
      requests = [];
      responder = () => ({ op: "replica_org_status", enabled: true, include_comments: false, conflicts: [] });
      const response = await cloudRoute.POST(cloudPost(body));
      expect([400, 409]).toContain(response.status);
      expect(requests.every((request) => request.op === "replica_org_status")).toBe(true);
    }

    requests = [];
    responder = () => ({ op: "replica_org_status", enabled: true, include_comments: false, conflicts: [conflict] });
    const sentinel = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: "view:work", choose: "delete", confirm: true }),
    );
    expect(sentinel.status).toBe(400);
    expect(requests).toHaveLength(0);

    requests = [];
    responder = () => ({ op: "replica_org_status", enabled: true, include_comments: false, conflicts: [conflict] });
    const arbitrary = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: "view:work", action: "delete", confirm: true }),
    );
    expect(arbitrary.status).toBe(400);
    expect(requests).toEqual([{ op: "replica_org_status" }]);

    requests = [];
    responder = (request) => {
      if (request.op === "replica_org_status") {
        return { op: "replica_org_status", enabled: true, include_comments: false, conflicts: [conflict] };
      }
      throw new Error("stale candidate must not resolve");
    };
    const stale = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: "view:work", choose: "b:9", confirm: true }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_status" }]);
  });

  test("allows a collection name-collision candidate delete only for the conflicting collection", async () => {
    const collectionKey = "collection:00000000-0000-4000-8000-000000000001";
    const nameConflict = {
      key: "collection_name:shared",
      kind: "name_collision",
      effective: { key: collectionKey, action: "set", value: {} },
      winner: null,
      candidates: [
        { key: collectionKey, id: "00000000-0000-4000-8000-000000000001", name: "Shared", action: "set", value: {} },
        {
          key: "collection:00000000-0000-4000-8000-000000000002",
          id: "00000000-0000-4000-8000-000000000002",
          name: "Shared",
          action: "set",
          value: {},
        },
      ],
    };
    requests = [];
    responder = (request) => {
      if (request.op === "replica_org_status") {
        return { op: "replica_org_status", enabled: true, include_comments: false, conflicts: [nameConflict] };
      }
      return {
        op: "replica_org_resolve",
        key: collectionKey,
        resolved: true,
        action: "delete",
        applied: 1,
        effective: { action: "delete" },
        conflicts: [],
      };
    };
    const allowed = await cloudRoute.POST(
      cloudPost({ op: "replica_org_resolve", key: collectionKey, action: "delete", confirm: true }),
    );
    expect(allowed.status).toBe(200);
    expect(requests).toEqual([
      { op: "replica_org_status" },
      { op: "replica_org_resolve", key: collectionKey, action: "delete" },
    ]);

    requests = [];
    responder = () => ({ op: "replica_org_status", enabled: true, include_comments: false, conflicts: [nameConflict] });
    const outside = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_resolve",
        key: "collection:00000000-0000-4000-8000-000000000099",
        action: "delete",
        confirm: true,
      }),
    );
    expect(outside.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_status" }]);

    requests = [];
    responder = (request) => {
      if (request.op === "replica_org_status") {
        return { op: "replica_org_status", enabled: true, include_comments: false, conflicts: [nameConflict] };
      }
      return {
        op: "replica_org_resolve",
        key: collectionKey,
        resolved: true,
        action: "set",
        applied: 1,
        effective: { action: "set", value: { id: "00000000-0000-4000-8000-000000000001", name: "Renamed" } },
        conflicts: [],
      };
    };
    const renamed = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_resolve",
        key: collectionKey,
        action: "set",
        value: {
          id: "00000000-0000-4000-8000-000000000001",
          name: "Renamed",
          description: "client tamper",
          rules: [],
        },
        confirm: true,
      }),
    );
    expect(renamed.status).toBe(200);
    expect(requests).toEqual([
      { op: "replica_org_status" },
      {
        op: "replica_org_resolve",
        key: collectionKey,
        action: "set",
        value: { id: "00000000-0000-4000-8000-000000000001", name: "Renamed" },
      },
    ]);

    requests = [];
    responder = (request) => {
      if (request.op === "replica_org_status") {
        return { op: "replica_org_status", enabled: true, include_comments: false, conflicts: [nameConflict] };
      }
      return {
        op: "replica_org_resolve",
        key: collectionKey,
        resolved: true,
        action: "set",
        applied: 1,
        effective: { action: "set", value: { id: "00000000-0000-4000-8000-000000000001", name: "Renamed" } },
        conflicts: [],
      };
    };
    const renamedByConflictKey = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_resolve",
        key: "collection_name:shared",
        action: "set",
        value: { id: "00000000-0000-4000-8000-000000000001", name: "Renamed" },
        confirm: true,
      }),
    );
    expect(renamedByConflictKey.status).toBe(200);
    expect(requests).toEqual([
      { op: "replica_org_status" },
      {
        op: "replica_org_resolve",
        key: collectionKey,
        action: "set",
        value: { id: "00000000-0000-4000-8000-000000000001", name: "Renamed" },
      },
    ]);

    requests = [];
    responder = () => ({ op: "replica_org_status", enabled: true, include_comments: false, conflicts: [nameConflict] });
    const sameName = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_resolve",
        key: collectionKey,
        action: "set",
        value: { id: "00000000-0000-4000-8000-000000000001", name: "Shared" },
        confirm: true,
      }),
    );
    expect(sameName.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_status" }]);
  });

  test("hides private comment conflicts when include_comments is off", async () => {
    const commentConflict = {
      key: `mark:${REV_A}:1:comment`,
      kind: "concurrent_update",
      effective: { action: "set", value: { label: "private note" } },
      winner: "a:1",
      candidates: [{ op: "a:1", action: "set", value: { label: "private note" } }],
    };
    requests = [];
    responder = () => ({
      op: "replica_org_status",
      enabled: true,
      include_comments: false,
      conflicts: [commentConflict],
    });
    const hidden = await cloudRoute.POST(
      cloudPost({
        op: "replica_org_resolve",
        key: commentConflict.key,
        choose: "a:1",
        confirm: true,
      }),
    );
    expect(hidden.status).toBe(409);
    expect(requests).toEqual([{ op: "replica_org_status" }]);
  });
});
