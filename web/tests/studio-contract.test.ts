import { beforeEach, describe, expect, test } from "bun:test";
import { handleStudioPost } from "../lib/studio-route";
import { handleSessionsGet } from "../lib/sessions-route";
import { getSessionPage, type SessionQuery } from "../lib/sivtr";
import type { SessionPage } from "../lib/sivtr";

type Handler = (request: unknown) => unknown;
let requests: unknown[] = [];
let responder: Handler = () => {
  throw new Error("unexpected daemon request");
};

function fakeDaemon<T>(request: unknown): Promise<T> {
  requests.push(request);
  return Promise.resolve(responder(request) as T);
}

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

function postStudio(body: unknown, headers: Record<string, string> = {}) {
  return handleStudioPost(studioPost(body, headers), fakeDaemon);
}

function libraryPage(state: string) {
  return {
    op: "library_list",
    state,
    total: 1,
    count: 1,
    offset: 0,
    limit: 100,
    items: [
      {
        session: "terminal/alpha",
        global_id: "global-alpha",
        provider: "terminal",
        session_id: "alpha",
        title: "Alpha",
        cwd: "/private/repo",
        workspace_key: "private-key",
        project: "private-project",
        record_count: 2,
        started_at: null,
        ended_at: null,
        state,
        tags: [],
        collections: [],
      },
    ],
    counts: { active: 0, archived: 1, trashed: 0 },
  };
}

beforeEach(() => {
  requests = [];
  responder = () => {
    throw new Error("unexpected daemon request");
  };
});

describe("web session state API", () => {
  test("forwards active, archived, trashed, and all states to the daemon", async () => {
    for (const state of ["active", "archived", "trashed", "all"]) {
      requests = [];
      responder = () => ({
        total: 1,
        rows: [
          {
            provider: "terminal",
            session_id: "alpha",
            title: "Alpha",
            record_count: 1,
            starred: false,
            size: 1,
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            library_state: state === "all" ? "archived" : state,
          },
        ],
        workspaces: [],
        providers: [],
      });
      const response = await handleSessionsGet(
        new Request(`http://localhost/api/sessions?state=${state}&q=%20%20`),
        (query: SessionQuery) => getSessionPage(query, fakeDaemon),
      );
      expect(response.status).toBe(200);
      const body = await response.json();
      expect(requests).toHaveLength(1);
      const request = requests[0] as {
        WebSessions: { state: string | null; query: string | null };
      };
      expect(request.WebSessions.state).toBe(state);
      expect(request.WebSessions.query).toBeNull();
      expect(body.sessions[0].libraryState).toBe(
        state === "all" ? "archived" : state,
      );
    }
  });

  test("rejects an unsupported state without calling the daemon", async () => {
    let calls = 0;
    const response = await handleSessionsGet(
      new Request("http://localhost/api/sessions?state=deleted"),
      async () => {
        calls += 1;
        return { sessions: [], total: 0, workspaces: [], providers: [] } satisfies SessionPage;
      },
    );
    expect(response.status).toBe(400);
    expect(calls).toBe(0);
    expect(requests).toHaveLength(0);
  });
});

describe("studio library API", () => {
  test("forwards state filters and clears an empty query", async () => {
    responder = () => libraryPage("archived");
    const response = await postStudio({ op: "library_list", state: "archived", query: "   " });
    expect(response.status).toBe(200);
    expect(requests).toEqual([{ op: "library_list", state: "archived" }]);
    const body = await response.json();
    expect(body.state).toBe("archived");
    expect(body.items[0].cwd).toBeUndefined();
    expect(body.items[0].workspace_key).toBeUndefined();
    expect(body.items[0].project).toBeUndefined();
  });

  test("accepts every documented state and rejects unknown fields or states", async () => {
    for (const state of ["active", "archived", "trashed", "all"]) {
      requests = [];
      responder = () => libraryPage(state);
      const response = await postStudio({ op: "library_list", state, query: "alpha" });
      expect(response.status).toBe(200);
      expect(requests).toEqual([
        { op: "library_list", state, query: "alpha" },
      ]);
    }
    const invalidState = await postStudio({ op: "library_list", state: "deleted" });
    expect(invalidState.status).toBe(400);
    const invalidField = await postStudio({ op: "library_list", state: "active", command: "ls" });
    expect(invalidField.status).toBe(400);
    expect(requests).toHaveLength(1);
  });

  test("restores sessions through the allowlisted same-origin operation", async () => {
    responder = () => ({
      op: "library_restore",
      state: "active",
      audit: 7,
      changed: [
        {
          session: "terminal/alpha",
          global_id: "global-alpha",
          provider: "terminal",
          session_id: "alpha",
          before: "archived",
          after: "active",
          cwd: "/private/repo",
        },
      ],
      unchanged: [
        {
          session: "terminal/beta",
          global_id: "global-beta",
          state: "active",
        },
      ],
    });
    const response = await postStudio({ op: "library_restore", sessions: ["terminal/alpha"] });
    expect(response.status).toBe(200);
    expect(requests).toEqual([
      { op: "library_restore", sessions: ["terminal/alpha"] },
    ]);
    const body = await response.json();
    expect(body).toEqual({
      op: "library_restore",
      state: "active",
      audit: 7,
      changed: [
        {
          session: "terminal/alpha",
          global_id: "global-alpha",
          before: "archived",
          after: "active",
        },
      ],
      unchanged: [
        { session: "terminal/beta", global_id: "global-beta", state: "active" },
      ],
    });
  });

  test("requires a same-origin JSON request and rejects arbitrary operations or fields", async () => {
    const missingOrigin = await postStudio(
      { op: "library_restore", sessions: ["terminal/alpha"] },
      { origin: "" },
    );
    expect(missingOrigin.status).toBe(403);
    const crossOrigin = await postStudio(
      { op: "library_restore", sessions: ["terminal/alpha"] },
      { origin: "https://evil.example" },
    );
    expect(crossOrigin.status).toBe(403);
    const wrongType = await handleStudioPost(
      new Request("http://localhost/api/studio", {
        method: "POST",
        headers: {
          "content-type": "text/plain",
          origin: "http://localhost",
          host: "localhost",
        },
        body: JSON.stringify({ op: "library_restore", sessions: ["terminal/alpha"] }),
      }),
      fakeDaemon,
    );
    expect(wrongType.status).toBe(415);
    for (const body of [
      { op: "library_restore", sessions: [] },
      { op: "library_restore", sessions: [""] },
      { op: "library_restore", sessions: ["terminal/alpha"], command: "rm -rf /" },
      { op: "library_purge", sessions: ["terminal/alpha"] },
      { op: "drive_offload", session: "terminal/alpha" },
    ]) {
      const response = await postStudio(body);
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });

  test("maps daemon conflicts and unavailable operations to explicit statuses", async () => {
    responder = () => {
      throw new Error("view conflict: expected head does not match abc");
    };
    const conflict = await postStudio({
      op: "show",
      revision: "0".repeat(64),
      name: "draft",
      expected: "1".repeat(64),
    });
    expect(conflict.status).toBe(409);

    responder = () => {
      throw new Error("operation not available on this interface");
    };
    const unavailable = await postStudio({ op: "views" });
    expect(unavailable.status).toBe(403);
  });
});
