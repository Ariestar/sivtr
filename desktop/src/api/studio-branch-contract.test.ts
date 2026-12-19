import { beforeEach, describe, expect, test } from "nsh/test";
import { handleStudioPost } from "./studio-route";

type Handler = (request: unknown) => unknown;
let requests: unknown[] = [];
let responder: Handler = () => {
  throw new Error("unexpected daemon request");
};

async function fakeDaemon(request: Record<string, unknown>) {
  requests.push(request);
  return responder(request);
}

const studioRoute = {
  POST: (request: Request) => handleStudioPost(request, fakeDaemon),
};

async function expectErrorContains(response: Response, needle: string) {
  const body = await response.json() as { error?: unknown };
  expect(typeof body.error).toBe("string");
  expect(String(body.error)).toContain(needle);
}

const REV_BASE = "a".repeat(64);
const REV_DONOR = "b".repeat(64);
const REV_MERGED = "c".repeat(64);
const REV_OTHER = "d".repeat(64);
const SECRET_PATH = "/private/secret/repo";
const WINDOWS_SECRET = "C:\\Users\\alice\\private";

function studioPost(
  body: unknown,
  headers: Record<string, string> = {},
): Request {
  return new Request("http://localhost/api/studio", {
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

function workItem(
  revision: string,
  index: number,
  text: string,
  source = "claude/session-a",
) {
  return {
    source,
    revision,
    index,
    kind: "event",
    value: { kind: "message", role: "user", text, at: "2026-01-01T00:00:00Z" },
  };
}

function graphPayload(overrides: Record<string, unknown> = {}) {
  return {
    nodes: [
      {
        id: `revision:${REV_BASE}`,
        kind: "revision",
        revision: REV_BASE,
        available: true,
        item_count: 2,
        sources: [{ source: "claude/session-a", revision: REV_BASE, items: 2 }],
        views: ["work"],
        checkpoints: ["cp-view"],
        workspace_checkpoints: [
          {
            checkpoint: "ws-1",
            label: "before refactor",
            target_kind: "revision",
            target_id: REV_BASE,
            source: "capture_revision",
          },
        ],
        parents: [],
        children: [`branch:claude/branch-a`, `revision:${REV_MERGED}`],
        repo: SECRET_PATH,
      },
      {
        id: "branch:claude/branch-a",
        kind: "branch",
        canonical_id: "claude/branch-a",
        revision: REV_BASE,
        available: true,
        local_only: true,
        sources: [{ source: "claude/session-a", revision: REV_BASE, items: 2 }],
        parents: [`revision:${REV_BASE}`],
        children: [],
        tracked_diff: "secret diff",
      },
      {
        id: `revision:${REV_MERGED}`,
        kind: "revision",
        revision: REV_MERGED,
        available: false,
        item_count: 3,
        sources: [
          { source: "claude/session-a", revision: REV_BASE, items: 2 },
          { source: "claude/session-b", revision: REV_DONOR, items: 1 },
        ],
        views: [],
        checkpoints: [],
        parents: [`revision:${REV_BASE}`, `revision:${REV_DONOR}`],
        children: [],
      },
    ],
    edges: [
      {
        from: `revision:${REV_BASE}`,
        to: `revision:${REV_MERGED}`,
        relation: "merge",
        parent_revision: REV_BASE,
        provenance: { uses: [{ role: "base", selector: `revision:${REV_BASE}` }] },
        diff: { changed: 1, added: 2, removed: 0, unchanged: 1, left: `revision:${REV_BASE}` },
        cwd: SECRET_PATH,
      },
      {
        from: `revision:${REV_BASE}`,
        to: "branch:claude/branch-a",
        relation: "fork",
        parent_revision: REV_BASE,
        provenance: { role: "fork", revision: REV_BASE },
        diff: null,
      },
    ],
    cycles: [
      {
        nodes: [`revision:${REV_BASE}`, `revision:${REV_OTHER}`],
        edges: [
          { from: `revision:${REV_BASE}`, to: `revision:${REV_OTHER}`, relation: "derive" },
        ],
        repo: SECRET_PATH,
      },
    ],
    duplicates: [
      {
        from: `revision:${REV_BASE}`,
        to: `revision:${REV_OTHER}`,
        relation: "derive",
        parent_revision: null,
        count: 2,
      },
    ],
    warnings: ["revision `deadbeef` is referenced by lineage"],
    node_count: 3,
    edge_count: 2,
    focus: `revision:${REV_BASE}`,
    debug_path: SECRET_PATH,
    ...overrides,
  };
}

function comparePayload(overrides: Record<string, unknown> = {}) {
  return {
    left: {
      selector: `revision:${REV_BASE}`,
      resolved_as: "revision",
      node: `revision:${REV_BASE}`,
      kind: "revision",
      canonical_id: null,
      branch: null,
      revision: REV_BASE,
    },
    right: {
      selector: "branch:claude/branch-a",
      resolved_as: "branch",
      node: "branch:claude/branch-a",
      kind: "branch",
      canonical_id: "claude/branch-a",
      branch: "claude/branch-a",
      revision: REV_DONOR,
    },
    relationship: "diverged",
    first_fork_point: null,
    first_fork_points: [`revision:${REV_BASE}`, `revision:${REV_OTHER}`],
    common_ancestors: [`revision:${REV_BASE}`, `revision:${REV_OTHER}`],
    left_upstream: [`revision:${REV_OTHER}`],
    right_upstream: [],
    left_revision: REV_BASE,
    right_revision: REV_DONOR,
    common_sources: [
      {
        source: "claude/session-a",
        left_snapshots: [REV_BASE],
        right_snapshots: [REV_OTHER],
        snapshots_match: false,
      },
    ],
    source_changed: true,
    diff: {
      left: REV_BASE,
      right: REV_DONOR,
      changed: 1,
      added: 1,
      removed: 0,
      unchanged: 1,
      changes: [
        {
          index: 2,
          before: workItem(REV_BASE, 2, "old text"),
          after: workItem(REV_DONOR, 2, "new text", "claude/session-b"),
        },
      ],
    },
    cycles: [],
    duplicates: [],
    warnings: [],
    cwd: SECRET_PATH,
    ...overrides,
  };
}

function mergeBase() {
  return {
    selector: `revision:${REV_BASE}`,
    resolved_as: "revision",
    revision: REV_BASE,
    branch: null,
  };
}

function mergePreviewPayload(overrides: Record<string, unknown> = {}) {
  return {
    preview: true,
    applied: false,
    created: false,
    revision: REV_MERGED,
    revision_preexisting: false,
    would_create_revision: true,
    item_count: 3,
    items: [
      workItem(REV_BASE, 1, "base-1"),
      workItem(REV_DONOR, 2, "donor-2", "claude/session-b"),
      workItem(REV_BASE, 2, "base-2"),
    ],
    base: mergeBase(),
    sources: [
      {
        selector: `revision:${REV_DONOR}`,
        resolved_as: "revision",
        revision: REV_DONOR,
        branch: null,
        indices: [2],
        at: 2,
        count: 1,
        items: [
          {
            source: "claude/session-b",
            revision: REV_DONOR,
            index: 2,
            kind: "event",
            record_ref: null,
          },
        ],
      },
    ],
    lineage: {
      parents: [
        {
          kind: "revision",
          id: REV_BASE,
          revision: REV_BASE,
          relation: "merge",
          provenance: { uses: [{ role: "base" }] },
        },
        {
          kind: "revision",
          id: REV_DONOR,
          revision: REV_DONOR,
          relation: "merge",
          provenance: { uses: [{ role: "source", indices: [2], at: 2 }] },
        },
      ],
      sources: [
        { source: "claude/session-a", revision: REV_BASE, items: 2 },
        { source: "claude/session-b", revision: REV_DONOR, items: 1 },
      ],
      recorded: false,
    },
    head: null,
    diff: {
      left: REV_BASE,
      right: REV_MERGED,
      changed: 1,
      added: 1,
      removed: 0,
      unchanged: 1,
      changes: [
        {
          index: 2,
          before: workItem(REV_BASE, 2, "base-2"),
          after: workItem(REV_DONOR, 2, "donor-2", "claude/session-b"),
        },
      ],
    },
    debug_path: SECRET_PATH,
    ...overrides,
  };
}

function mergeAppliedPayload(overrides: Record<string, unknown> = {}) {
  return mergePreviewPayload({
    preview: false,
    applied: true,
    created: true,
    would_create_revision: undefined,
    lineage: {
      parents: [
        {
          kind: "revision",
          id: REV_BASE,
          revision: REV_BASE,
          relation: "merge",
          provenance: { uses: [{ role: "base" }] },
        },
        {
          kind: "revision",
          id: REV_DONOR,
          revision: REV_DONOR,
          relation: "merge",
          provenance: { uses: [{ role: "source", indices: [2], at: 2 }] },
        },
      ],
      sources: [
        { source: "claude/session-a", revision: REV_BASE, items: 2 },
        { source: "claude/session-b", revision: REV_DONOR, items: 1 },
      ],
      recorded: true,
    },
    ...overrides,
  });
}

function workspaceListPayload() {
  return {
    links: [
      {
        checkpoint: "ws-1",
        target: { kind: "branch", id: "claude/branch-a" },
        revision: REV_DONOR,
        label: "before refactor",
        repo: SECRET_PATH,
        repo_root: WINDOWS_SECRET,
        head: "0123456789abcdef0123456789abcdef01234567",
        branch: "main",
        created_at: "2026-01-02T03:04:05Z",
        source: "link",
        tracked_diff: "secret diff body",
      },
    ],
    count: 1,
    internal: SECRET_PATH,
  };
}

beforeEach(() => {
  requests = [];
  responder = () => {
    throw new Error("unexpected daemon request");
  };
});

describe("studio branch graph API", () => {
  test("rebuilds a revision-focused request and projects an exact graph shape", async () => {
    responder = () => graphPayload();
    const response = await studioRoute.POST(
      studioPost({ op: "branch_graph", revision: REV_BASE }),
    );
    expect(response.status).toBe(200);
    expect(requests).toEqual([{ op: "branch_graph", revision: REV_BASE }]);
    const body = await response.json();
    expect(body.node_count).toBe(3);
    expect(body.focus).toBe(`revision:${REV_BASE}`);
    expect(body.nodes).toHaveLength(3);
    expect(body.nodes[0]).toEqual({
      id: `revision:${REV_BASE}`,
      kind: "revision",
      revision: REV_BASE,
      available: true,
      item_count: 2,
      sources: [{ source: "claude/session-a", revision: REV_BASE, items: 2 }],
      views: ["work"],
      checkpoints: ["cp-view"],
      workspace_checkpoints: [
        {
          checkpoint: "ws-1",
          label: "before refactor",
          target_kind: "revision",
          target_id: REV_BASE,
          source: "capture_revision",
        },
      ],
      parents: [],
      children: [`branch:claude/branch-a`, `revision:${REV_MERGED}`],
    });
    expect(body.nodes[1].local_only).toBe(true);
    expect(body.nodes[2].parents).toEqual([`revision:${REV_BASE}`, `revision:${REV_DONOR}`]);
    expect(body.edges[0]).toEqual({
      from: `revision:${REV_BASE}`,
      to: `revision:${REV_MERGED}`,
      relation: "merge",
      parent_revision: REV_BASE,
      provenance: { uses: [{ role: "base", selector: `revision:${REV_BASE}` }] },
      diff: { changed: 1, added: 2, removed: 0, unchanged: 1 },
    });
    expect(body.edges[1].diff).toBeNull();
    expect(body.cycles).toEqual([
      {
        nodes: [`revision:${REV_BASE}`, `revision:${REV_OTHER}`],
        edges: [
          { from: `revision:${REV_BASE}`, to: `revision:${REV_OTHER}`, relation: "derive" },
        ],
      },
    ]);
    expect(body.duplicates[0].parent_revision).toBeNull();
    const serialized = JSON.stringify(body);
    expect(serialized).not.toContain(SECRET_PATH);
    expect(serialized).not.toContain("tracked_diff");
    expect(serialized).not.toContain("debug_path");
    expect(body.repo).toBeUndefined();
  });

  test("accepts a branch focus and rejects invalid or excess fields", async () => {
    responder = () => graphPayload({ focus: "branch:claude/branch-a" });
    const ok = await studioRoute.POST(
      studioPost({ op: "branch_graph", branch: "claude/branch-a" }),
    );
    expect(ok.status).toBe(200);
    expect(requests).toEqual([{ op: "branch_graph", branch: "claude/branch-a" }]);

    requests = [];
    responder = () => graphPayload();
    const prefixed = await studioRoute.POST(
      studioPost({ op: "branch_graph", revision: `revision:${REV_BASE}` }),
    );
    expect(prefixed.status).toBe(200);
    expect(requests).toEqual([{ op: "branch_graph", revision: `revision:${REV_BASE}` }]);

    requests = [];
    for (const body of [
      { op: "branch_graph", branch: "claude/branch-a", revision: REV_BASE },
      { op: "branch_graph", revision: "view:work" },
      { op: "branch_graph", revision: REV_BASE.slice(0, 63) },
      { op: "branch_graph", branch: "claude/branch-a\u0000" },
      { op: "branch_graph", branch: "revision:" + REV_BASE },
      { op: "branch_graph", include_diff: true },
      { op: "branch_graph", node: `revision:${REV_BASE}` },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });

  test("rejects malformed graph payloads with 502 instead of passing them through", async () => {
    responder = () => graphPayload({ nodes: "nope" });
    const missingNodes = await studioRoute.POST(studioPost({ op: "branch_graph" }));
    expect(missingNodes.status).toBe(502);

    responder = () => graphPayload({
      nodes: [{ id: `revision:${REV_BASE}`, kind: "revision", parents: null, children: [] }],
    });
    const badParents = await studioRoute.POST(studioPost({ op: "branch_graph" }));
    expect(badParents.status).toBe(502);

    responder = () => graphPayload({ edges: undefined });
    const missingEdges = await studioRoute.POST(studioPost({ op: "branch_graph" }));
    expect(missingEdges.status).toBe(502);
  });
});

describe("studio branch compare API", () => {
  test("forwards only revision/branch selectors and projects ancestry, sources and diff", async () => {
    responder = () => comparePayload();
    const response = await studioRoute.POST(
      studioPost({
        op: "branch_compare",
        left: `revision:${REV_BASE}`,
        right: "branch:claude/branch-a",
      }),
    );
    expect(response.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_compare",
        left: `revision:${REV_BASE}`,
        right: "branch:claude/branch-a",
      },
    ]);
    const body = await response.json();
    expect(body.relationship).toBe("diverged");
    expect(body.first_fork_point).toBeNull();
    expect(body.first_fork_points).toEqual([`revision:${REV_BASE}`, `revision:${REV_OTHER}`]);
    expect(body.common_ancestors).toEqual([`revision:${REV_BASE}`, `revision:${REV_OTHER}`]);
    expect(body.source_changed).toBe(true);
    expect(body.common_sources[0].snapshots_match).toBe(false);
    expect(body.diff.left).toBe(REV_BASE);
    expect(body.diff.right).toBe(REV_DONOR);
    expect(body.diff.changes).toHaveLength(1);
    expect(body.diff.changes[0].index).toBe(2);
    expect(body.diff.changes[0].after.source).toBe("claude/session-b");
    expect(JSON.stringify(body)).not.toContain(SECRET_PATH);

    requests = [];
    responder = () => comparePayload();
    const named = await studioRoute.POST(
      studioPost({ op: "branch_compare", left: "view:work", right: "checkpoint:cp-view" }),
    );
    expect(named.status).toBe(200);
    expect(requests).toEqual([
      { op: "branch_compare", left: "view:work", right: "checkpoint:cp-view" },
    ]);
  });

  test("rejects non-version selectors, paths, unknown fields and malformed responses", async () => {
    for (const body of [
      { op: "branch_compare", left: "session:claude/a", right: `revision:${REV_BASE}` },
      { op: "branch_compare", left: "source:claude/a", right: `revision:${REV_BASE}` },
      { op: "branch_compare", left: `revision:${REV_BASE}`, right: SECRET_PATH },
      { op: "branch_compare", left: "work", right: `revision:${REV_BASE}` },
      { op: "branch_compare", left: `revision:${REV_BASE.slice(0, 8)}`, right: `revision:${REV_BASE}` },
      { op: "branch_compare", left: "branch:", right: `revision:${REV_BASE}` },
      { op: "branch_compare", left: "view:", right: `revision:${REV_BASE}` },
      { op: "branch_compare", left: `revision:${REV_BASE}`, right: `revision:${REV_OTHER}`, cwd: SECRET_PATH },
      { op: "branch_compare", left: `revision:${REV_BASE}` },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);

    responder = () => comparePayload({ relationship: "invented" });
    const badRelationship = await studioRoute.POST(
      studioPost({
        op: "branch_compare",
        left: `revision:${REV_BASE}`,
        right: `revision:${REV_DONOR}`,
      }),
    );
    expect(badRelationship.status).toBe(502);

    responder = () => comparePayload({ diff: { left: REV_BASE, right: REV_DONOR } });
    const badDiff = await studioRoute.POST(
      studioPost({
        op: "branch_compare",
        left: `revision:${REV_BASE}`,
        right: `revision:${REV_DONOR}`,
      }),
    );
    expect(badDiff.status).toBe(502);
  });
});

describe("studio branch merge API", () => {
  const basePreviewBody = {
    op: "branch_merge",
    base: REV_BASE,
    sources: [{ revision: REV_DONOR, indices: [2], at: 2 }],
    preview: true,
  };

  test("preview rebuilds an immutable-revision request and projects the planned result", async () => {
    responder = () => mergePreviewPayload();
    const response = await studioRoute.POST(studioPost(basePreviewBody));
    expect(response.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_merge",
        base: REV_BASE,
        sources: [{ revision: REV_DONOR, indices: [2], at: 2 }],
        preview: true,
      },
    ]);
    const body = await response.json();
    expect(body.preview).toBe(true);
    expect(body.applied).toBe(false);
    expect(body.revision).toBe(REV_MERGED);
    expect(body.would_create_revision).toBe(true);
    expect(body.items).toHaveLength(3);
    expect(body.base).toEqual(mergeBase());
    expect(body.sources[0].indices).toEqual([2]);
    expect(body.sources[0].items[0].record_ref).toBeNull();
    expect(body.lineage.parents).toHaveLength(2);
    expect(body.lineage.recorded).toBe(false);
    expect(body.head).toBeNull();
    expect(body.diff.changes[0].index).toBe(2);
    expect(JSON.stringify(body)).not.toContain(SECRET_PATH);
    expect(body.debug_path).toBeUndefined();
  });

  test("previews keep head null because local merges never move a named head", async () => {
    responder = () => mergePreviewPayload();
    const response = await studioRoute.POST(studioPost(basePreviewBody));
    expect(response.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_merge",
        base: REV_BASE,
        sources: [{ revision: REV_DONOR, indices: [2], at: 2 }],
        preview: true,
      },
    ]);
    const body = await response.json();
    expect(body.head).toBeNull();
  });

  test("accepts explicitly prefixed immutable revision selectors for base and donor", async () => {
    responder = () => mergePreviewPayload();
    const response = await studioRoute.POST(
      studioPost({
        ...basePreviewBody,
        base: `revision:${REV_BASE}`,
        sources: [{ revision: `revision:${REV_DONOR}`, indices: [2], at: 2 }],
      }),
    );
    expect(response.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_merge",
        base: `revision:${REV_BASE}`,
        sources: [{ revision: `revision:${REV_DONOR}`, indices: [2], at: 2 }],
        preview: true,
      },
    ]);
  });

  test("apply requires preview_revision, verifies the preview, and forwards it for daemon re-check", async () => {
    const previewWithRevision = await studioRoute.POST(
      studioPost({ ...basePreviewBody, preview: true, preview_revision: REV_MERGED }),
    );
    expect(previewWithRevision.status).toBe(400);
    expect(requests).toHaveLength(0);

    const direct = await studioRoute.POST(
      studioPost({ ...basePreviewBody, preview: false }),
    );
    expect(direct.status).toBe(400);
    expect(requests).toHaveLength(0);
    await expectErrorContains(direct, "preview_revision");

    requests = [];
    responder = (request) => {
      const value = request as { preview: boolean };
      return value.preview ? mergePreviewPayload() : mergeAppliedPayload();
    };
    const response = await studioRoute.POST(
      studioPost({
        ...basePreviewBody,
        preview: false,
        preview_revision: REV_MERGED,
      }),
    );
    expect(response.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_merge",
        base: REV_BASE,
        sources: [{ revision: REV_DONOR, indices: [2], at: 2 }],
        preview: true,
      },
      {
        op: "branch_merge",
        base: REV_BASE,
        sources: [{ revision: REV_DONOR, indices: [2], at: 2 }],
        preview: false,
        preview_revision: REV_MERGED,
      },
    ]);
    const body = await response.json();
    expect(body.applied).toBe(true);
    expect(body.created).toBe(true);
    expect(body.revision).toBe(REV_MERGED);
    expect(body.lineage.recorded).toBe(true);
    expect(body.would_create_revision).toBeUndefined();
  });

  test("rejects stale previews and CAS conflicts without ever issuing the apply request", async () => {
    responder = () => mergePreviewPayload({ revision: REV_OTHER });
    const stale = await studioRoute.POST(
      studioPost({
        ...basePreviewBody,
        preview: false,
        preview_revision: REV_MERGED,
      }),
    );
    expect(stale.status).toBe(409);
    expect(requests).toHaveLength(1);
    await expectErrorContains(stale, "stale");

    requests = [];
    responder = () => {
      throw new Error("branch conflict: preview inputs changed");
    };
    const conflict = await studioRoute.POST(
      studioPost({
        ...basePreviewBody,
        preview: false,
        preview_revision: REV_MERGED,
      }),
    );
    expect(conflict.status).toBe(409);
    expect(requests).toHaveLength(1);
    expect((requests[0] as { preview: boolean }).preview).toBe(true);
    await expectErrorContains(conflict, "conflict");
  });

  test("maps conflicts raised by the apply call to 409 and keeps the error visible", async () => {
    let call = 0;
    responder = (request) => {
      call += 1;
      const value = request as { preview: boolean };
      if (value.preview) return mergePreviewPayload();
      if (call === 2) throw new Error("branch conflict: apply target changed");
      throw new Error("unexpected call");
    };
    const response = await studioRoute.POST(
      studioPost({
        ...basePreviewBody,
        preview: false,
        preview_revision: REV_MERGED,
      }),
    );
    expect(response.status).toBe(409);
    expect(requests).toHaveLength(2);
  });

  test("rejects non-revision bases, invalid selections, out-of-bounds values and extra fields", async () => {
    const tooManySources = Array.from({ length: 129 }, () => ({
      revision: REV_DONOR,
      indices: [1],
    }));
    const tooManyIndices = Array.from({ length: 10_001 }, (_, index) => index + 1);
    for (const body of [
      { ...basePreviewBody, base: "view:work" },
      { ...basePreviewBody, base: "branch:claude/branch-a" },
      { ...basePreviewBody, base: SECRET_PATH },
      { ...basePreviewBody, sources: [] },
      { ...basePreviewBody, sources: tooManySources },
      { ...basePreviewBody, sources: [{ revision: "branch:claude/branch-a", indices: [1] }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: [] }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: [0] }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: [1, 1] }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: [100_001] }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: tooManyIndices }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: [1], at: 0 }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: [1], at: 100_002 }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, turns: [1] }] },
      { ...basePreviewBody, sources: [{ revision: REV_DONOR, indices: [1], extra: true }] },
      { ...basePreviewBody, preview: undefined },
      { ...basePreviewBody, preview: "true" },
      { ...basePreviewBody, expected: REV_BASE },
      { ...basePreviewBody, name: "work", expected: "not-a-hash" },
      { ...basePreviewBody, name: "   " },
      { ...basePreviewBody, name: "work\u0000" },
      { ...basePreviewBody, extra: true },
      { ...basePreviewBody, preview: false },
      { ...basePreviewBody, preview: false, preview_revision: "short" },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });

  test("rejects malformed merge payloads with 502", async () => {
    responder = () => mergePreviewPayload({ lineage: { parents: "nope", sources: [], recorded: false } });
    const badLineage = await studioRoute.POST(studioPost(basePreviewBody));
    expect(badLineage.status).toBe(502);

    responder = () => mergePreviewPayload({ items: [{ source: "x" }] });
    const badItems = await studioRoute.POST(studioPost(basePreviewBody));
    expect(badItems.status).toBe(502);

    responder = () => mergePreviewPayload({ diff: null });
    const badDiff = await studioRoute.POST(studioPost(basePreviewBody));
    expect(badDiff.status).toBe(502);
  });
});

describe("studio branch workspace API", () => {
  test("lists, links and unlinks checkpoints through explicit fields and hides repository paths", async () => {
    responder = () => workspaceListPayload();
    const list = await studioRoute.POST(
      studioPost({ op: "branch_workspace", action: "list" }),
    );
    expect(list.status).toBe(200);
    expect(requests).toEqual([{ op: "branch_workspace", action: "list" }]);
    const listBody = await list.json();
    expect(listBody).toEqual({
      links: [
        {
          checkpoint: "ws-1",
          target: { kind: "branch", id: "claude/branch-a" },
          revision: REV_DONOR,
          label: "before refactor",
          head: "0123456789abcdef0123456789abcdef01234567",
          branch: "main",
          created_at: "2026-01-02T03:04:05Z",
          source: "link",
        },
      ],
      count: 1,
    });
    const serialized = JSON.stringify(listBody);
    expect(serialized).not.toContain(SECRET_PATH);
    expect(serialized).not.toContain(WINDOWS_SECRET);
    expect(serialized).not.toContain("repo");
    expect(serialized).not.toContain("tracked_diff");

    requests = [];
    responder = () => workspaceListPayload();
    const filtered = await studioRoute.POST(
      studioPost({
        op: "branch_workspace",
        action: "list",
        checkpoint: "ws-1",
        target: `revision:${REV_DONOR}`,
      }),
    );
    expect(filtered.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_workspace",
        action: "list",
        checkpoint: "ws-1",
        target: `revision:${REV_DONOR}`,
      },
    ]);

    requests = [];
    responder = () => ({
      linked: true,
      created: true,
      target: { kind: "branch", id: "claude/branch-a", revision: REV_DONOR },
      checkpoint: "ws-1",
      checkpoint_revision: null,
      repo: SECRET_PATH,
    });
    const linked = await studioRoute.POST(
      studioPost({
        op: "branch_workspace",
        action: "link",
        checkpoint: "ws-1",
        target: "branch:claude/branch-a",
      }),
    );
    expect(linked.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_workspace",
        action: "link",
        checkpoint: "ws-1",
        target: "branch:claude/branch-a",
      },
    ]);
    const linkedBody = await linked.json();
    expect(linkedBody).toEqual({
      linked: true,
      created: true,
      target: { kind: "branch", id: "claude/branch-a", revision: REV_DONOR },
      checkpoint: "ws-1",
      checkpoint_revision: null,
    });
    expect(JSON.stringify(linkedBody)).not.toContain(SECRET_PATH);

    requests = [];
    responder = () => ({
      unlinked: true,
      target: { kind: "revision", id: REV_BASE, revision: REV_BASE },
      checkpoint: "ws-1",
      removed: 1,
      explicit_removed: 0,
      implicit_removed: 1,
      repo: SECRET_PATH,
    });
    const unlinked = await studioRoute.POST(
      studioPost({
        op: "branch_workspace",
        action: "unlink",
        checkpoint: "ws-1",
        target: `revision:${REV_BASE}`,
      }),
    );
    expect(unlinked.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_workspace",
        action: "unlink",
        checkpoint: "ws-1",
        target: `revision:${REV_BASE}`,
      },
    ]);
    const unlinkedBody = await unlinked.json();
    expect(unlinkedBody.removed).toBe(1);
    expect(unlinkedBody.implicit_removed).toBe(1);
    expect(JSON.stringify(unlinkedBody)).not.toContain(SECRET_PATH);
  });

  test("never exposes restore or arbitrary workspace paths from the local route", async () => {
    for (const body of [
      {
        op: "branch_workspace",
        action: "restore",
        checkpoint: "ws-1",
        target: SECRET_PATH,
        apply: true,
      },
      {
        op: "branch_workspace",
        action: "restore",
        checkpoint: "ws-1",
        target: "revision:" + REV_BASE,
      },
      { op: "branch_workspace", action: "link", checkpoint: "ws-1", target: SECRET_PATH },
      { op: "branch_workspace", action: "link", checkpoint: "ws-1", target: "session:claude/a" },
      { op: "branch_workspace", action: "link", checkpoint: "ws-1", target: "source:claude/a" },
      { op: "branch_workspace", action: "link", checkpoint: "ws-1", target: "work" },
      { op: "branch_workspace", action: "unlink", checkpoint: "ws-1", target: "checkpoint:" },
      { op: "branch_workspace", action: "list", target: WINDOWS_SECRET },
      { op: "branch_workspace", action: "list", target: `revision:${REV_BASE}`, apply: true },
      { op: "branch_workspace", action: "link", checkpoint: "ws-1" },
      { op: "branch_workspace", action: "link", checkpoint: "", target: `revision:${REV_BASE}` },
      { op: "branch_workspace", action: "link", checkpoint: "ws-1\u0000", target: `revision:${REV_BASE}` },
      { op: "branch_workspace", action: "nope" },
      { op: "branch_workspace", action: "list", checkpoint: 42 },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);

    responder = () => ({
      linked: true,
      created: true,
      target: { kind: "revision", id: REV_BASE, revision: REV_BASE },
      checkpoint: "ws-1",
      checkpoint_revision: REV_BASE,
    });
    const namedTarget = await studioRoute.POST(
      studioPost({
        op: "branch_workspace",
        action: "link",
        checkpoint: "ws-1",
        target: "view:work",
      }),
    );
    expect(namedTarget.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "branch_workspace",
        action: "link",
        checkpoint: "ws-1",
        target: "view:work",
      },
    ]);
  });

  test("rejects malformed workspace payloads with 502", async () => {
    responder = () => ({ links: [{ checkpoint: "ws-1", target: "branch" }], count: 1 });
    const badList = await studioRoute.POST(
      studioPost({ op: "branch_workspace", action: "list" }),
    );
    expect(badList.status).toBe(502);

    responder = () => ({ linked: "yes", created: true, target: {}, checkpoint: "ws-1" });
    const badLink = await studioRoute.POST(
      studioPost({
        op: "branch_workspace",
        action: "link",
        checkpoint: "ws-1",
        target: `revision:${REV_BASE}`,
      }),
    );
    expect(badLink.status).toBe(502);
  });
});

describe("branch API same-origin boundary", () => {
  test("rejects missing origin, cross-origin and non-JSON requests before touching the daemon", async () => {
    const missingOrigin = await studioRoute.POST(
      studioPost({ op: "branch_graph" }, { origin: "" }),
    );
    expect(missingOrigin.status).toBe(403);
    const crossOrigin = await studioRoute.POST(
      studioPost({ op: "branch_merge", base: REV_BASE, sources: [], preview: true }, {
        origin: "https://evil.example",
      }),
    );
    expect(crossOrigin.status).toBe(403);
    const wrongType = await studioRoute.POST(
      new Request("http://localhost/api/studio", {
        method: "POST",
        headers: {
          "content-type": "text/plain",
          origin: "http://localhost",
          host: "localhost",
        },
        body: JSON.stringify({ op: "branch_workspace", action: "list" }),
      }),
    );
    expect(wrongType.status).toBe(415);
    expect(requests).toHaveLength(0);
  });
});

describe("studio branch merge named-head restriction", () => {
  const basePreviewBody = {
    op: "branch_merge",
    base: REV_BASE,
    sources: [{ revision: REV_DONOR, indices: [2], at: 2 }],
    preview: true,
  };

  test("forbids name/expected on branch_merge preview and apply while show keeps CAS naming", async () => {
    responder = () => mergePreviewPayload();
    requests = [];
    for (const body of [
      { ...basePreviewBody, name: "work", expected: REV_BASE },
      { ...basePreviewBody, name: "work" },
      { ...basePreviewBody, expected: REV_BASE },
      {
        ...basePreviewBody,
        preview: false,
        preview_revision: REV_MERGED,
        name: "work",
        expected: REV_BASE,
      },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);

    requests = [];
    responder = (request) => {
      const payload = request as { op?: string };
      if (payload.op === "show") {
        throw new Error("view conflict: expected head does not match " + REV_OTHER);
      }
      throw new Error("unexpected daemon request");
    };
    const casConflict = await studioRoute.POST(
      studioPost({
        op: "show",
        revision: REV_MERGED,
        name: "work",
        expected: REV_BASE,
      }),
    );
    expect(casConflict.status).toBe(409);
    expect(requests).toEqual([{ op: "show", revision: REV_MERGED, name: "work", expected: REV_BASE }]);
  });
});

