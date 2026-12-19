import { expect, open, test } from "nsh/test";
import { bytesToBase64, sha256Hex } from "../lib/studio-protection";

const REV_A = "a".repeat(64);

const stats = {
  activeDays: 1,
  sessions: 1,
  records: 1,
  workspaces: 1,
  secretFindings: 0,
  starredSessions: 0,
  totalDurationMs: 1_800_000,
  providers: [{ key: "codex", sessions: 1, records: 1 }],
  projects: [],
  usage: {
    inputTokens: 100,
    outputTokens: 60,
    cacheReadTokens: 0,
    requests: 1,
    costMicrodollars: 0,
  },
};

const sessionsPage = {
  total: 1,
  rows: [
    {
      provider: "codex",
      session_id: "demo",
      title: "Fix the overview",
      cwd: "/home/dev/demo/app",
      started_at: "2026-12-19T10:00:00Z",
      ended_at: "2026-12-19T10:20:00Z",
      record_count: 1,
      starred: false,
      size: 512,
      input_tokens: 100,
      output_tokens: 60,
      cache_read_tokens: 0,
      library_state: "active",
    },
  ],
  workspaces: [{ key: "/home/dev/demo/app", sessions: 1, records: 1 }],
  providers: [{ key: "codex", sessions: 1, records: 1 }],
};

const cloudStatus = {
  generation: 3,
  local_sessions: 1,
  remote_sessions: 1,
  missing: [],
  changed: [],
  remote: "s3://bucket/sivtr/dev",
  device_id: "device-1",
  created_at: "2026-12-19T10:00:00Z",
};

const captureItems = {
  revision: REV_A,
  items: [
    {
      source: "codex/demo",
      revision: REV_A,
      index: 1,
      kind: "event",
      value: { kind: "message", role: "user", text: "Hello Studio" },
    },
    {
      source: "codex/demo",
      revision: REV_A,
      index: 2,
      kind: "event",
      value: { kind: "message", role: "assistant", text: "Ready to edit" },
    },
  ],
};

const branchGraph = {
  nodes: [
    {
      id: `revision:${REV_A}`,
      kind: "revision",
      revision: REV_A,
      item_count: 2,
      available: true,
      sources: [{ source: "codex/demo", revision: REV_A, items: 2 }],
      parents: [],
      children: [],
    },
  ],
  edges: [],
  cycles: [],
  duplicates: [],
  warnings: [],
  node_count: 1,
  edge_count: 0,
};

function fakeBackend() {
  return async (requestJson: string): Promise<string> => {
    const request: unknown = JSON.parse(requestJson);
    if (request === "WebStats") return JSON.stringify(stats);
    if (typeof request === "object" && request !== null && "WebSessions" in request) {
      return JSON.stringify(sessionsPage);
    }
    if (typeof request === "object" && request !== null && "WebCloudStatus" in request) {
      return JSON.stringify(cloudStatus);
    }
    if (typeof request === "object" && request !== null && "WebCloudSync" in request) {
      return JSON.stringify({ generation: 4 });
    }
    if (typeof request === "object" && request !== null && "Studio" in request) {
      const outer = request as { Studio: { request: Record<string, unknown> } };
      const op = outer.Studio.request.op;
      if (op === "capture") return JSON.stringify(captureItems);
      if (op === "views") return JSON.stringify([]);
      if (op === "checkpoints") return JSON.stringify([]);
      if (op === "marks") return JSON.stringify([]);
      if (op === "attachment_list") {
        return JSON.stringify({ revision: REV_A, attachments: [], total_bytes: 0 });
      }
      if (op === "branch_graph") return JSON.stringify(branchGraph);
      if (op === "branch_workspace") return JSON.stringify({ links: [], count: 0 });
      if (op === "branch_compare") {
        const selector = `revision:${REV_A}`;
        const resolved = {
          selector,
          resolved_as: selector,
          node: selector,
          kind: "revision",
          canonical_id: null,
          branch: null,
          revision: REV_A,
        };
        return JSON.stringify({
          left: resolved,
          right: resolved,
          relationship: "same",
          first_fork_point: selector,
          first_fork_points: [selector],
          common_ancestors: [selector],
          left_upstream: [],
          right_upstream: [],
          left_revision: REV_A,
          right_revision: REV_A,
          common_sources: [
            {
              source: "codex/demo",
              left_snapshots: [REV_A],
              right_snapshots: [REV_A],
              snapshots_match: true,
            },
          ],
          source_changed: false,
          diff: {
            left: REV_A,
            right: REV_A,
            changed: 0,
            added: 0,
            removed: 0,
            unchanged: 0,
            changes: [],
          },
          cycles: [],
          duplicates: [],
          warnings: [],
        });
      }
      throw new Error(`unexpected studio op: ${String(op)}`);
    }
    throw new Error(`unexpected daemon request: ${requestJson}`);
  };
}

const modules = {
  "sivtr-native": {
    "Backend.request": fakeBackend(),
  },
};

test("studio landing lists recent sessions and opens the workbench", async () => {
  const app = await open("../../App.tsx", {
    width: 1280,
    height: 820,
    modules,
  });
  await app.waitFor("id:library-screen");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-open-studio");
  await app.press("id:palette-item-open-studio");
  await app.waitFor("text:Session Studio");
  let texts = app.texts();
  expect(texts).toContain("Choose a session");
  expect(texts).toContain("Edit, branch, or compose");
  expect(texts).toContain("Save or distribute");
  expect(texts).toContain("Fix the overview");
  expect(texts).toContain("Open in Studio");

  await app.press("id:studio-open-codex/demo");
  await app.waitFor("text:Working draft");
  texts = app.texts();
  expect(texts).toContain("Working draft");
  expect(texts).toContain("Hello Studio");
  expect(texts).toContain("Save version");
  expect(texts).toContain("Independent drafts — edits affect the active destination only");
  expect(texts).toContain("Internal clipboard");
});

test("studio output and panel tabs render preview, reader, attachments, versions, compose, context and marks", async () => {
  const app = await open("../../App.tsx", {
    width: 1280,
    height: 820,
    modules,
  });
  await app.waitFor("id:library-screen");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-open-studio");
  await app.press("id:palette-item-open-studio");
  await app.waitFor("text:Session Studio");
  await app.press("id:studio-open-codex/demo");
  await app.waitFor("text:Working draft");

  await app.press("id:studio-output-reader");
  let text = app.texts().join("\n");
  expect(text).toContain("Reads every item in order.");
  expect(text).toContain("USER MESSAGE");

  await app.press("id:studio-output-attachments");
  await app.waitFor("text:Add attachment from this device");
  expect(app.texts().join("\n")).toContain("Choose file");

  await app.press("id:studio-panel-marks");
  expect(app.texts().join("\n")).toContain("ANNOTATIONS");
  expect(app.texts().join("\n")).toContain("Pin");

  await app.press("id:studio-panel-versions");
  expect(app.texts().join("\n")).toContain("SAVED VIEWS");
  expect(app.texts().join("\n")).toContain("CHECKPOINTS");

  await app.press("id:studio-panel-compose");
  expect(app.texts().join("\n")).toContain("CONCATENATION QUEUE");
  expect(app.texts().join("\n")).toContain("Add active draft");

  await app.press("id:studio-panel-context");
  expect(app.texts().join("\n")).toContain("Token budget");
  expect(app.texts().join("\n")).toContain("Preview context");
});

test("studio branch graph opens with lineage, compare, merge and workspace checkpoint panels", async () => {
  const app = await open("../../App.tsx", {
    width: 1280,
    height: 820,
    modules,
  });
  await app.waitFor("id:library-screen");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-open-studio");
  await app.press("id:palette-item-open-studio");
  await app.waitFor("text:Session Studio");
  await app.press("id:studio-open-codex/demo");
  await app.waitFor("text:Working draft");
  await app.press("id:studio-toggle-branches");
  await app.waitFor("text:Lineage graph");
  const texts = app.texts();
  expect(texts).toContain("Compare branches");
  expect(texts).toContain("Selective merge");
  expect(texts).toContain("Workspace checkpoints");
  expect(texts.join("\n")).toContain("All nodes are visible.");

  await app.press("text:Set as left");
  await app.press("text:Set as right");
  await app.press("text:Compare");
  await app.waitUntil(() =>
    app.texts().join("\n").includes("Same node or revision"),
  );
  const compared = app.texts().join("\n");
  expect(compared).toContain("First fork point:");
  expect(compared).toContain("No changed items.");
  expect(compared).toContain("snapshots match on shared sources");
});

test("studio item list supports row clicks and keyboard selection shortcuts", async () => {
  const app = await open("../../App.tsx", {
    width: 1280,
    height: 820,
    platform: "macos",
    modules,
  });
  await app.waitFor("id:library-screen");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-open-studio");
  await app.press("id:palette-item-open-studio");
  await app.waitFor("text:Session Studio");
  await app.press("id:studio-open-codex/demo");
  await app.waitFor("text:Working draft");

  await app.press("id:studio-item-1");
  await app.waitUntil(() => app.texts().join("\n").includes("1 selected"));
  await app.press("id:studio-item-2");
  await app.waitUntil(() => app.texts().join("\n").includes("2 selected"));

  await app.keyboard.press("i");
  await app.waitUntil(() => app.texts().join("\n").includes("0 selected"));
  await app.keyboard.press("a");
  await app.waitUntil(() => app.texts().join("\n").includes("2 selected"));

  await app.keyboard.press("escape");
  await app.waitUntil(() => app.texts().join("\n").includes("0 selected"));

  await app.keyboard.press("space");
  await app.waitUntil(() => app.texts().join("\n").includes("1 selected"));
  await app.keyboard.press("up");
  await app.keyboard.press("space");
  await app.waitUntil(() => app.texts().join("\n").includes("2 selected"));
});

test("studio draft edits, save version CAS, field action dialog and share handoff stay local", async () => {
  const REV_B = "b".repeat(64);
  const REV_C = "c".repeat(64);
  const REV_D = "e".repeat(64);
  const DIGEST = "d".repeat(64);
  const revisions = [REV_A, REV_B, REV_C, REV_D];
  let revIndex = 0;
  let items: {
    source: string;
    revision: string;
    index: number;
    kind: "event" | "record";
    value: Record<string, unknown>;
  }[] = [
    {
      source: "codex/demo",
      revision: REV_A,
      index: 1,
      kind: "event",
      value: { kind: "message", role: "user", text: "Hello Studio" },
    },
    {
      source: "codex/demo",
      revision: REV_A,
      index: 2,
      kind: "event",
      value: { kind: "message", role: "assistant", text: "Ready to edit" },
    },
  ];
  const views: { name: string; revision: string }[] = [];
  const requests: Record<string, unknown>[] = [];

  function setPointer(target: Record<string, unknown>, path: string, value: string) {
    const token = path.split("/").slice(1)[0] ?? "";
    target[token] = value;
  }

  function applyEdits(edits: Record<string, unknown>[]) {
    let next = items.map((entry) => ({
      ...entry,
      value: JSON.parse(JSON.stringify(entry.value)) as Record<string, unknown>,
    }));
    for (const edit of edits) {
      const action = edit.action;
      if (action === "keep") {
        const indices = (edit.indices as number[]).map((value) => value - 1);
        next = next.filter((_, index) => indices.includes(index));
      } else if (action === "exclude") {
        const indices = (edit.indices as number[]).map((value) => value - 1);
        next = next.filter((_, index) => !indices.includes(index));
      } else if (action === "order") {
        const order = edit.indices as number[];
        next = order.map((position) => next[position - 1]);
      } else if (action === "replace" || action === "mask") {
        const target = next[(edit.index as number) - 1];
        if (target) {
          setPointer(
            target.value as Record<string, unknown>,
            String(edit.path),
            action === "mask" ? "[masked]" : String(edit.value),
          );
        }
      }
    }
    items = next;
  }

  const handler = async (requestJson: string): Promise<string> => {
    const request: unknown = JSON.parse(requestJson);
    if (request === "WebStats") return JSON.stringify(stats);
    if (typeof request === "object" && request !== null && "WebSessions" in request) {
      return JSON.stringify(sessionsPage);
    }
    if (typeof request === "object" && request !== null && "WebCloudStatus" in request) {
      return JSON.stringify(cloudStatus);
    }
    if (typeof request === "object" && request !== null && "Studio" in request) {
      const payload = (request as { Studio: { request: Record<string, unknown> } }).Studio.request;
      requests.push(payload);
      const op = payload.op;
      if (op === "capture") return JSON.stringify({ revision: revisions[revIndex], items });
      if (op === "views") return JSON.stringify(views);
      if (op === "checkpoints") return JSON.stringify([]);
      if (op === "marks") return JSON.stringify([]);
      if (op === "mark") {
        return JSON.stringify([
          { index: payload.index, kind: payload.kind, label: payload.label ?? "" },
        ]);
      }
      if (op === "attachment_list") {
        return JSON.stringify({ revision: revisions[revIndex], attachments: [], total_bytes: 0 });
      }
      if (op === "edit") {
        applyEdits(payload.edits as Record<string, unknown>[]);
        revIndex = Math.min(revIndex + 1, revisions.length - 1);
        return JSON.stringify({ revision: revisions[revIndex], items });
      }
      if (op === "show") {
        if (typeof payload.name === "string") {
          const name = payload.name;
          const revision = String(payload.revision);
          const existing = views.findIndex((view) => view.name === name);
          if (existing >= 0) views[existing] = { name, revision };
          else views.push({ name, revision });
          return JSON.stringify({ revision, items });
        }
        return JSON.stringify({ revision: payload.revision, items });
      }
      if (op === "history") return JSON.stringify([]);
      if (op === "fork") {
        return JSON.stringify({ session_id: "codex/branch-1", revision: payload.revision });
      }
      if (op === "field_encrypt") {
        items = items.map((entry) => ({
          ...entry,
          value: { ...entry.value, text: `sivtr-field-v1:${"ab".repeat(37)}` },
        }));
        revIndex = revisions.length - 1;
        return JSON.stringify({ revision: revisions[revIndex], items });
      }
      if (op === "disclose") {
        return JSON.stringify({
          op: "disclose",
          revision: payload.revision,
          digest: DIGEST,
          scope: "session",
          include_attachments: payload.include_attachments === true,
          session: "codex/demo",
          record_count: 1,
          attachment_count: 0,
          attachment_bytes: 0,
          record_bytes: 12,
          redactions: 0,
          warnings: [],
          records: [{ ref: "codex/demo/1", title: "Hello Studio", parts: 1, bytes: 12 }],
          attachments: [],
          export: {
            records: [
              {
                work_ref: "codex/demo/1",
                title: "Hello Studio",
                parts: [{ kind: "message", role: "user", content: { Text: { content: "Hello Studio" } } }],
              },
            ],
            attachments: [],
          },
        });
      }
      throw new Error(`unexpected studio op: ${String(op)}`);
    }
    throw new Error(`unexpected daemon request: ${requestJson}`);
  };

  const app = await open("../../App.tsx", {
    width: 1280,
    height: 820,
    modules: { "sivtr-native": { "Backend.request": handler } },
  });
  await app.waitFor("id:library-screen");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-open-studio");
  await app.press("id:palette-item-open-studio");
  await app.waitFor("text:Session Studio");
  await app.press("id:studio-open-codex/demo");
  await app.waitFor("text:Working draft");

  // Select the second item and exclude it via an allowlisted edit.
  await app.press("id:studio-item-check-2");
  expect(app.texts().join("\n")).toContain("1 selected");
  await app.press("text:Exclude selected");
  await app.waitUntil(() => app.texts().join("\n").includes("Excluded 1 selected item(s)."));
  const excludeRequest = requests.find((entry) => entry.op === "edit");
  expect(excludeRequest).toMatchObject({
    op: "edit",
    revision: REV_A,
    edits: [{ action: "exclude", indices: [2] }],
  });
  expect(app.texts().join("\n")).toContain("Draft bbbbbbbbbbbb");

  // Edit the focused message text from the inspector.
  await app.clear("label:Edit text for Message text");
  await app.type("label:Edit text for Message text", "Edited locally");
  await app.press("text:Save text");
  await app.waitUntil(() => app.texts().join("\n").includes("Draft cccccccccccc"));
  const replaceRequest = requests.filter((entry) => entry.op === "edit").pop();
  expect(replaceRequest).toMatchObject({
    op: "edit",
    revision: REV_B,
    edits: [{ action: "replace", index: 1, path: "/text", value: "Edited locally" }],
  });
  expect(app.texts().join("\n")).toContain("Edited locally");

  // Field action dialog requires the transient 64-hex key and never echoes it.
  const fieldKey = "0123456789abcdef".repeat(4);
  await app.press("label:Select field Message text for masking or field actions");
  await app.press("text:Encrypt fields (1)");
  await app.waitFor("text:Encrypt selected fields?");
  expect(app.texts().join("\n")).toContain("Field key (64 hexadecimal characters = 32 raw bytes)");
  await app.type("label:Field key (64 hexadecimal characters)", fieldKey);
  await app.press("text:Encrypt fields");
  await app.waitUntil(() => app.texts().join("\n").includes("Draft eeeeeeeeeeee"));
  let stageText = app.texts().join("\n");
  expect(stageText).toContain("Encrypt fields created derived revision eeeeeeeeeeee from cccccccccccc");
  expect(stageText).toContain("encrypted envelope · key required to decrypt");
  expect(stageText).not.toContain(fieldKey);
  expect(requests.find((entry) => entry.op === "field_encrypt")).toMatchObject({
    op: "field_encrypt",
    revision: REV_C,
    fields: [{ index: 1, path: "/text" }],
    key: fieldKey,
  });

  // Save the working revision as the named view (CAS show).
  await app.press("text:Save version");
  await app.waitUntil(() => app.texts().join("\n").includes("Head eeeeeeeeeeee"));
  const saveRequest = requests.find((entry) => entry.op === "show" && entry.name);
  expect(saveRequest).toMatchObject({
    op: "show",
    revision: REV_D,
    name: "branch-codex-demo",
  });

  // Local branch fork is confirmed first, then reports the new local session.
  await app.press("text:Create local branch");
  await app.waitFor("text:Create local branch?");
  expect(app.texts().join("\n")).toContain(
    "A new session is written to this device from revision eeeeeeeeeeee (1 item(s)).",
  );
  await app.press("text:Create branch");
  await app.waitUntil(() => app.texts().join("\n").includes("codex/branch-1"));
  expect(app.texts().join("\n")).toContain("Open branch");
  expect(requests.find((entry) => entry.op === "fork")).toMatchObject({
    op: "fork",
    revision: REV_D,
  });

  // Share destination keeps its own independent draft seeded at the captured revision.
  await app.press("id:studio-dest-share");
  await app.waitFor("text:Share disclosure");
  expect(app.texts().join("\n")).toContain("Draft aaaaaaaaaaaa · Head —");
  await app.press("text:Preview disclosure");
  await app.waitUntil(() => app.texts().join("\n").includes("PREVIEW DIGEST"));
  expect(app.texts().join("\n")).toContain(DIGEST);
  await app.press("id:share-confirm-checkbox");
  await app.waitFor("text:Copy command");
  await app.press("text:Copy command");
  await app.waitUntil(() => app.clipboard() !== null);
  expect(app.clipboard()).toBe(
    `sivtr studio share_snapshot ${REV_A} --confirm --preview ${DIGEST} --expires 7d`,
  );
  expect(app.texts().join("\n")).toContain("Copied command");

  // Switching back restores the Branch draft's independent revision and head.
  await app.press("id:studio-dest-branch");
  await app.waitUntil(() => app.texts().join("\n").includes("Draft eeeeeeeeeeee · Head eeeeeeeeeeee"));
});

test("studio attachments pick, hash, attach, verify, list references and detach by reference", async () => {
  const REV_B = "b".repeat(64);
  const REV_C = "c".repeat(64);
  const bytes = new TextEncoder().encode("attachment-body");
  const expectedHash = await sha256Hex(bytes);
  const encoded = bytesToBase64(bytes);
  let revision = REV_A;
  let attachments: Record<string, unknown>[] = [];
  const requests: Record<string, unknown>[] = [];
  const attachmentMeta = {
    index: 3,
    hash: expectedHash,
    media_type: "text/plain",
    name: "note.txt",
    at: "2026-12-19T10:00:00Z",
    bytes: bytes.length,
  };

  const handler = async (requestJson: string): Promise<string> => {
    const request: unknown = JSON.parse(requestJson);
    if (request === "WebStats") return JSON.stringify(stats);
    if (typeof request === "object" && request !== null && "WebSessions" in request) {
      return JSON.stringify(sessionsPage);
    }
    if (typeof request === "object" && request !== null && "WebCloudStatus" in request) {
      return JSON.stringify(cloudStatus);
    }
    if (typeof request === "object" && request !== null && "Studio" in request) {
      const payload = (request as { Studio: { request: Record<string, unknown> } }).Studio.request;
      requests.push(payload);
      const op = payload.op;
      if (op === "capture") return JSON.stringify(captureItems);
      if (op === "views") return JSON.stringify([]);
      if (op === "checkpoints") return JSON.stringify([]);
      if (op === "marks") return JSON.stringify([]);
      if (op === "attachment_list") {
        return JSON.stringify({
          revision: payload.revision,
          attachments: payload.revision === revision ? attachments : [],
          total_bytes: payload.revision === revision
            ? attachments.reduce((sum, entry) => sum + (entry.bytes as number), 0)
            : 0,
        });
      }
      if (op === "attachment_attach") {
        revision = REV_B;
        attachments = [
          {
            ...attachmentMeta,
            source: payload.source,
            origin_revision: payload.revision,
          },
        ];
        return JSON.stringify({
          revision,
          items: captureItems.items,
          attachment: attachmentMeta,
        });
      }
      if (op === "attachment_verify") {
        const hashes = payload.hashes as string[];
        return JSON.stringify({
          attachments: hashes.map((hash) => ({
            hash,
            bytes: bytes.length,
            verified: true,
          })),
          total_bytes: bytes.length,
        });
      }
      if (op === "attachment_refs") {
        return JSON.stringify({
          hash: payload.hash,
          refs: [
            {
              revision: REV_B,
              source: "codex/demo",
              origin_revision: REV_A,
              ...attachmentMeta,
            },
          ],
          count: 1,
          truncated: false,
        });
      }
      if (op === "attachment_detach") {
        revision = REV_C;
        attachments = [];
        return JSON.stringify({
          revision,
          items: captureItems.items,
          removed: attachmentMeta,
          remaining_refs: 0,
        });
      }
      throw new Error(`unexpected studio op: ${String(op)}`);
    }
    throw new Error(`unexpected daemon request: ${requestJson}`);
  };

  const app = await open("../../App.tsx", {
    width: 1280,
    height: 820,
    modules: { "sivtr-native": { "Backend.request": handler } },
  });
  await app.waitFor("id:library-screen");
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-open-studio");
  await app.press("id:palette-item-open-studio");
  await app.waitFor("text:Session Studio");
  await app.press("id:studio-open-codex/demo");
  await app.waitFor("text:Working draft");
  await app.press("id:studio-output-attachments");
  await app.waitFor("text:Add attachment from this device");

  app.onPick(() => [{ name: "note.txt", type: "text/plain", data: bytes }]);
  await app.press("text:Choose file");
  await app.waitUntil(() => app.texts().join("\n").includes("Picked: note.txt · text/plain"));
  expect(app.picks().length).toBe(1);
  expect(app.picks()[0]).toMatchObject({ kind: "files", multiple: false });

  await app.press("text:Add attachment");
  await app.waitFor("text:Add attachment as a derived revision?");
  const confirmText = app.texts().join("\n");
  expect(confirmText).toContain("note.txt");
  expect(confirmText).toContain(expectedHash);
  await app.press("id:attachment-confirm-add");
  await app.waitUntil(() => app.texts().join("\n").includes('Added attachment "note.txt"'));
  const attachRequest = requests.find((entry) => entry.op === "attachment_attach");
  expect(attachRequest).toMatchObject({
    op: "attachment_attach",
    revision: REV_A,
    media_type: "text/plain",
    name: "note.txt",
    expected_hash: expectedHash,
    source: "codex/demo",
    data: encoded,
  });

  await app.waitUntil(() => app.texts().join("\n").includes("Preview metadata"));
  await app.press("text:Verify payload");
  await app.waitUntil(() =>
    app.texts().join("\n").includes("Verified: stored payload matches its SHA-256 and 15 byte size."),
  );
  expect(requests.find((entry) => entry.op === "attachment_verify")).toMatchObject({
    op: "attachment_verify",
    hashes: [expectedHash],
  });

  await app.press("text:References");
  await app.waitUntil(() => app.texts().join("\n").includes("References: 1"));
  expect(requests.find((entry) => entry.op === "attachment_refs")).toMatchObject({
    op: "attachment_refs",
    hash: expectedHash,
  });

  await app.press("text:Remove by reference");
  await app.waitFor("text:Remove attachment reference?");
  await app.press("id:attachment-confirm-remove");
  await app.waitUntil(() => app.texts().join("\n").includes("Removed attachment reference"));
  await app.waitUntil(() => app.texts().join("\n").includes("Draft cccccccccccc"));
  expect(requests.find((entry) => entry.op === "attachment_detach")).toMatchObject({
    op: "attachment_detach",
    revision: REV_B,
    index: 3,
    source: "codex/demo",
  });
});
