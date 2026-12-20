import { beforeEach, describe, expect, test } from "nsh/test";
import { handleThreadPost } from "./thread-route";

let requests: Record<string, unknown>[] = [];
let responder: (request: Record<string, unknown>) => Promise<unknown> = async () => {
  throw new Error("unexpected request");
};

function post(body: unknown, headers: Record<string, string> = {}): Request {
  return new Request("http://localhost/api/thread", {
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

function call(body: unknown, headers: Record<string, string> = {}) {
  return handleThreadPost(post(body, headers), async (request) => {
    requests.push(request);
    return responder(request);
  });
}

beforeEach(() => {
  requests = [];
  responder = async () => ({ ok: true });
});

describe("Thread desktop API contract", () => {
  test("forwards allowlisted Thread operations with validated fields", async () => {
    responder = async () => ({
      total: 1,
      offset: 0,
      limit: 25,
      threads: [{ id: "thread-1", title: "One" }],
    });
    const response = await call({
      op: "thread_list",
      space: " personal ",
      query: "  fix  ",
      offset: 0,
      limit: 25,
      extraUnknown: true,
    });
    expect(response.status).toBe(400);
    expect(requests).toHaveLength(0);

    const ok = await call({
      op: "thread_list",
      space: " personal ",
      query: "  fix  ",
      origin: "authored",
      offset: 0,
      limit: 25,
    });
    expect(ok.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "thread_list",
        space: "personal",
        query: "fix",
        origin: "authored",
        offset: 0,
        limit: 25,
      },
    ]);

    const show = await call({
      op: "thread_show",
      thread: "thread-1",
      turn_offset: 0,
      turn_limit: 20,
      include_items: true,
    });
    expect(show.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_show",
      thread: "thread-1",
      turn_offset: 0,
      turn_limit: 20,
      include_items: true,
    });
  });

  test("rejects execution, cloud, and publishing fields it does not allow", async () => {
    for (const body of [
      { op: "thread_continue", thread: "t", node: "local", cwd: "/repo", consent: true },
      { op: "thread_live_create", provider: "codex" },
      { op: "thread_sync", direction: "both", remote: "s3://bucket" },
      { op: "thread_share", thread: "t", confirm: true },
      { op: "thread_create", title: "x", command: ["ls"] },
      { op: "thread_edit", thread: "t", edits: [{ action: "drop", index: 1 }] },
      { op: "thread_merge", thread: "t", sources: [{ thread: "x", unknown: 1 }] },
      { op: "not_an_op" },
    ]) {
      const response = await call(body);
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });

  test("validates Version share confirmation and continue planning safety fields", async () => {
    const noDigest = await call({ op: "thread_share", thread: "t", confirm: true });
    expect(noDigest.status).toBe(400);
    const badDigest = await call({
      op: "thread_share",
      thread: "t",
      confirm: true,
      preview: "not-a-digest",
    });
    expect(badDigest.status).toBe(400);
    const okShare = await call({
      op: "thread_share",
      thread: "t",
      version: "1".repeat(64),
      confirm: true,
      preview: "a".repeat(64),
      mode: "device",
      recipient: "peer-1",
      include_attachments: true,
    });
    expect(okShare.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_share",
      thread: "t",
      version: "1".repeat(64),
      confirm: true,
      preview: "a".repeat(64),
      mode: "device",
      recipient: "peer-1",
      include_attachments: true,
    });

    const noConsent = await call({
      op: "thread_continue_plan",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: false,
    });
    expect(noConsent.status).toBe(400);
    const relative = await call({
      op: "thread_continue_plan",
      thread: "t",
      node: "local",
      cwd: "repo",
      consent: true,
    });
    expect(relative.status).toBe(400);
    const okPlan = await call({
      op: "thread_continue_plan",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
    });
    expect(okPlan.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_continue_plan",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
    });
  });

  test("forwards node-local binding metadata and validates its fields", async () => {
    const bind = await call({
      op: "thread_bind",
      thread: "t",
      provider: "codex",
      session_id: "sess-1",
      cwd: "/repo",
      transport: "acp",
      capabilities: ["resume", "replay"],
      lease_holder: "node-a",
      until: "2027-01-01T00:00:00Z",
      expected: "a".repeat(64),
      replace: true,
    });
    expect(bind.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_bind",
      thread: "t",
      provider: "codex",
      session_id: "sess-1",
      cwd: "/repo",
      transport: "acp",
      capabilities: ["resume", "replay"],
      lease_holder: "node-a",
      until: "2027-01-01T00:00:00Z",
      expected: "a".repeat(64),
      replace: true,
    });

    const relative = await call({
      op: "thread_bind",
      thread: "t",
      provider: "codex",
      session_id: "sess-1",
      cwd: "repo",
    });
    expect(relative.status).toBe(400);
    const unknown = await call({
      op: "thread_bind",
      thread: "t",
      provider: "codex",
      session_id: "sess-1",
      cwd: "/repo",
      command: ["ls"],
    });
    expect(unknown.status).toBe(400);
    const unbind = await call({ op: "thread_unbind", thread: "t" });
    expect(unbind.status).toBe(200);
    expect(requests.at(-1)).toEqual({ op: "thread_unbind", thread: "t" });
  });

  test("validates streaming ACP continuation start and poll fields", async () => {
    const start = await call({
      op: "thread_continue_stream_start",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
      prompt: "go",
      provider: "codex",
      command: ["codex-acp", "--stdio"],
    });
    expect(start.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_continue_stream_start",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
      prompt: "go",
      provider: "codex",
      command: ["codex-acp", "--stdio"],
    });
    const noCommand = await call({
      op: "thread_continue_stream_start",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
      command: [],
    });
    expect(noCommand.status).toBe(400);
    const relative = await call({
      op: "thread_continue_stream_start",
      thread: "t",
      node: "local",
      cwd: "repo",
      consent: true,
      command: ["codex-acp"],
    });
    expect(relative.status).toBe(400);
    const noConsent = await call({
      op: "thread_continue_stream_start",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: false,
      command: ["codex-acp"],
    });
    expect(noConsent.status).toBe(400);
    const poll = await call({
      op: "thread_stream_poll",
      job_id: "stream-1",
      cursor: 4,
    });
    expect(poll.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_stream_poll",
      job_id: "stream-1",
      cursor: 4,
    });
  });

  test("maps Thread error codes to HTTP statuses and rejects cross-origin mutations", async () => {
    responder = async () => {
      throw new Error("head_conflict: expected head differs (current head: abc)");
    };
    const conflict = await call({ op: "thread_append", thread: "t", text: "x" });
    expect(conflict.status).toBe(409);
    expect((await conflict.json()).code).toBe("head_conflict");

    responder = async () => {
      throw new Error("invalid_thread: unknown thread `t`");
    };
    const invalid = await call({ op: "thread_show", thread: "t" });
    expect(invalid.status).toBe(400);

    const crossOrigin = await call(
      { op: "thread_list" },
      { origin: "http://evil.example" },
    );
    expect(crossOrigin.status).toBe(403);
  });
});
