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
      query: "  fix  ",
      active: true,
      offset: 0,
      limit: 25,
    });
    expect(ok.status).toBe(200);
    expect(requests).toEqual([
      {
        op: "thread_list",
        query: "fix",
        active: true,
        offset: 0,
        limit: 25,
      },
    ]);
    const legacySpace = await call({ op: "thread_list", space: "personal" });
    expect(legacySpace.status).toBe(400);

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
      { op: "thread_new", title: "Retired alias" },
      { op: "thread_undo", thread: "t" },
      { op: "thread_migrate" },
      { op: "thread_create", title: "No inherited policy", policy: "inherit" },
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
    const noCommand = await call({
      op: "thread_continue_plan",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
    });
    expect(noCommand.status).toBe(400);
    const okPlan = await call({
      op: "thread_continue_plan",
      thread: "t",
      version: "1".repeat(64),
      node: "local",
      cwd: "/repo",
      consent: true,
      provider: "codex",
      command: ["codex-acp", "--stdio"],
      prompt: "continue",
    });
    expect(okPlan.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_continue_plan",
      thread: "t",
      version: "1".repeat(64),
      node: "local",
      cwd: "/repo",
      consent: true,
      provider: "codex",
      command: ["codex-acp", "--stdio"],
      prompt: "continue",
    });
  });

  test("forwards pinned Thread updates and rejects removed binding operations", async () => {
    const pinned = await call({ op: "thread_update", thread: "t", pinned: true });
    expect(pinned.status).toBe(200);
    expect(requests.at(-1)).toEqual({ op: "thread_update", thread: "t", pinned: true });

    for (const body of [
      { op: "thread_bind", thread: "t", provider: "codex", session_id: "s", cwd: "/repo" },
      { op: "thread_unbind", thread: "t" },
    ]) {
      const response = await call(body);
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(1);
  });

  test("validates streaming ACP continuation start and poll fields", async () => {
    const start = await call({
      op: "thread_continue_stream_start",
      thread: "t",
      version: "2".repeat(64),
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
      version: "2".repeat(64),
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

  test("forwards attention snapshot, policy, answer and task operations with validation", async () => {
    const snapshot = await call({ op: "attention_snapshot", thread: " thread-1 " });
    expect(snapshot.status).toBe(200);
    expect(requests.at(-1)).toEqual({ op: "attention_snapshot", thread: "thread-1" });

    const all = await call({ op: "attention_snapshot" });
    expect(all.status).toBe(200);
    expect(requests.at(-1)).toEqual({ op: "attention_snapshot" });

    const policy = await call({ op: "attention_policy", thread: "thread-1", policy: "quiet" });
    expect(policy.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "attention_policy",
      thread: "thread-1",
      policy: "quiet",
    });
    for (const body of [
      { op: "attention_policy", thread: "t", policy: "loud" },
      { op: "attention_policy", policy: "watch" },
      { op: "attention_policy", thread: "t", policy: "watch", extra: true },
    ]) {
      expect((await call(body)).status).toBe(400);
    }

    const answer = await call({ op: "attention_answer", request: "req-1", option: "allow-once" });
    expect(answer.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "attention_answer",
      request: "req-1",
      option: "allow-once",
    });
    for (const body of [
      { op: "attention_answer", request: "req-1" },
      { op: "attention_answer", option: "allow-once" },
      { op: "attention_answer", request: "req-1", option: "allow-once", consent: true },
    ]) {
      expect((await call(body)).status).toBe(400);
    }

    const createTask = await call({ op: "attention_task", title: "Fix CI" });
    expect(createTask.status).toBe(200);
    expect(requests.at(-1)).toEqual({ op: "attention_task", title: "Fix CI" });
    const doneTask = await call({ op: "attention_task", id: "task-1", done: true });
    expect(doneTask.status).toBe(200);
    const linkTask = await call({
      op: "attention_task",
      id: "task-1",
      thread: "thread-1",
      unlink: true,
    });
    expect(linkTask.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "attention_task",
      id: "task-1",
      thread: "thread-1",
      unlink: true,
    });
    for (const body of [
      { op: "attention_task" },
      { op: "attention_task", done: true },
      { op: "attention_task", title: "x", done: "yes" },
      { op: "attention_task", title: "x", unknown: 1 },
    ]) {
      expect((await call(body)).status).toBe(400);
    }
  });

  test("forwards workspace-scoped Thread lists with archive filters", async () => {
    const archived = await call({
      op: "thread_list",
      workspaces: [" demo ", "other"],
      active: false,
      archived: true,
      include_archived: true,
      offset: 0,
      limit: 25,
    });
    expect(archived.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_list",
      workspaces: ["demo", "other"],
      active: false,
      archived: true,
      include_archived: true,
      offset: 0,
      limit: 25,
    });
    for (const body of [
      { op: "thread_list", workspaces: "demo" },
      { op: "thread_list", workspaces: ["demo", 2] },
      { op: "thread_list", workspaces: Array.from({ length: 257 }, (_, index) => `w${index}`) },
      { op: "thread_list", workspaces: ["bad\u0007key"] },
    ]) {
      expect((await call(body)).status).toBe(400);
    }
  });

  test("passes argv verbatim, including empty and whitespace-only arguments", async () => {
    const command = ["printf", "[%s]", " ready ", "", " "];
    for (const op of ["terminal_start", "thread_continue_plan", "thread_continue_stream_start"]) {
      const base = { op, thread: "t", cwd: "/repo", consent: true, ...(op === "terminal_start" ? {} : {node:"local"}) };
      expect((await call({...base,command})).status).toBe(200);
      expect(requests.at(-1)?.command).toEqual(command);
      expect((await call({...base,command:["printf", 2]})).status).toBe(400);
    }
  });

  test("validates terminal execution consent, cwd and argv fields", async () => {
    const start = await call({
      op: "terminal_start",
      thread: "thread-1",
      cwd: "/repo",
      command: ["git", "status"],
      consent: true,
    });
    expect(start.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "terminal_start",
      thread: "thread-1",
      cwd: "/repo",
      command: ["git", "status"],
      consent: true,
    });
    for (const body of [
      { op: "terminal_start", thread: "t", cwd: "/repo", command: ["git"] },
      { op: "terminal_start", thread: "t", cwd: "/repo", command: ["git"], consent: false },
      { op: "terminal_start", thread: "t", cwd: "repo", command: ["git"], consent: true },
      { op: "terminal_start", thread: "t", cwd: "/repo", command: [], consent: true },
      { op: "terminal_start", thread: "t", cwd: "/repo", command: [" "], consent: true },
      { op: "terminal_start", thread: "t", cwd: "/repo", command: ["git"], consent: true, env: {} },
      { op: "terminal_start", cwd: "/repo", command: ["git"], consent: true },
    ]) {
      expect((await call(body)).status).toBe(400);
    }

    const input = await call({
      op: "terminal_input",
      id: "term-1",
      text: "ls\n",
      consent: true,
    });
    expect(input.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "terminal_input",
      id: "term-1",
      text: "ls\n",
      consent: true,
    });
    for (const body of [
      { op: "terminal_input", id: "term-1", text: "ls" },
      { op: "terminal_input", id: "term-1", text: "ls", consent: false },
      { op: "terminal_input", id: "term-1", text: "", consent: true },
      { op: "terminal_input", text: "ls", consent: true },
      { op: "terminal_input", id: "term-1", text: "ls", consent: true, shell: true },
    ]) {
      expect((await call(body)).status).toBe(400);
    }

    const read = await call({ op: "terminal_read", id: "term-1" });
    expect(read.status).toBe(200);
    expect(requests.at(-1)).toEqual({ op: "terminal_read", id: "term-1" });
    const stop = await call({ op: "terminal_stop", id: "term-1" });
    expect(stop.status).toBe(200);
    expect(requests.at(-1)).toEqual({ op: "terminal_stop", id: "term-1" });
    for (const body of [
      { op: "terminal_read" },
      { op: "terminal_stop" },
      { op: "terminal_stop", id: "term-1", force: true },
    ]) {
      expect((await call(body)).status).toBe(400);
    }
  });

  test("validates streaming cancellation and participant/fresh continuation fields", async () => {
    const cancel = await call({ op: "thread_continue_stream_cancel", job_id: "stream-1" });
    expect(cancel.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_continue_stream_cancel",
      job_id: "stream-1",
    });
    expect((await call({ op: "thread_continue_stream_cancel" })).status).toBe(400);
    expect(
      (await call({ op: "thread_continue_stream_cancel", job_id: "stream-1", force: true })).status,
    ).toBe(400);

    const start = await call({
      op: "thread_continue_stream_start",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
      command: ["codex-acp", "--stdio"],
      prompt: "go",
      participant: "reviewer",
      fresh: true,
      turns: ["turn-1"],
    });
    expect(start.status).toBe(200);
    expect(requests.at(-1)).toEqual({
      op: "thread_continue_stream_start",
      thread: "t",
      node: "local",
      cwd: "/repo",
      consent: true,
      command: ["codex-acp", "--stdio"],
      prompt: "go",
      participant: "reviewer",
      fresh: true,
      turns: ["turn-1"],
    });
    expect(
      (
        await call({
          op: "thread_continue_stream_start",
          thread: "t",
          node: "local",
          cwd: "/repo",
          consent: true,
          command: ["codex-acp"],
          participant: "bad\u0007name",
        })
      ).status,
    ).toBe(400);
  });

  test("maps Thread error codes to HTTP statuses and rejects cross-origin mutations", async () => {
    responder = async () => {
      throw new Error("head_conflict: expected head differs (current head: abc)");
    };
    const conflict = await call({ op: "thread_append", thread: "t", text: "x" });
    expect(conflict.status).toBe(409);
    expect((await conflict.json()).code).toBe("head_conflict");

    responder = async () => {
      throw new Error("run_conflict: run is still active");
    };
    expect((await call({ op: "thread_append", thread: "t", text: "x" })).status).toBe(409);

    responder = async () => {
      throw new Error("not_found: unknown thread `t`");
    };
    const missing = await call({ op: "thread_show", thread: "t" });
    expect(missing.status).toBe(404);
    expect((await missing.json()).code).toBe("not_found");

    responder = async () => {
      throw new Error("forbidden_scope: share is read-only");
    };
    expect((await call({ op: "thread_show", thread: "t" })).status).toBe(403);

    responder = async () => {
      throw new Error("invalid_thread: unknown thread `t`");
    };
    const invalid = await call({ op: "thread_show", thread: "t" });
    expect(invalid.status).toBe(400);

    responder = async () => {
      throw new Error("execution_rejected: consent missing");
    };
    expect((await call({ op: "thread_show", thread: "t" })).status).toBe(400);

    const crossOrigin = await call(
      { op: "thread_list" },
      { origin: "http://evil.example" },
    );
    expect(crossOrigin.status).toBe(403);
  });

  test("validates immutable handoff, local MCP configuration and scoped changes", async () => {
    const command = {op:"thread_continue_stream_start", node:"local", thread:"t", cwd:"/repo", consent:true, command:["agent"]};
    const source = {references:["thread/t@v/turn"],reference_digest:"a".repeat(64),fresh:true};
    const tool = {name:"local",command:"tool",args:["--stdio"]};
    for (const invalid of [
      {...command,...source, fresh:false}, {...command,...source, reference_digest:"bad"},
      {...command,...source, turns:["other"]}, {...command,mcp_servers:[tool,tool]},
      {...command,mcp_servers:[{...tool,env:{}}]}, {...command,mcp_servers:[{...tool,args:[2]}]},
      {op:"attention_changes",thread:"t",run_id:"r",cwd:"/other"},
      {op:"attention_task_activity"},{op:"attention_preview",references:[]},
    ]) expect((await call(invalid)).status).toBe(400);
    expect(requests).toHaveLength(0);
    const valid={...command,...source,mcp_servers:[tool]};
    expect((await call(valid)).status).toBe(200);
    expect(requests[0]).toEqual(valid);
  });

  test("agent discovery accepts no caller-supplied fields", async () => {
    expect((await call({ op: "agent_catalog" })).status).toBe(200);
    expect(requests[0]).toEqual({ op: "agent_catalog" });
    expect((await call({ op: "agent_catalog", command: ["sh"] })).status).toBe(400);
  });
});
