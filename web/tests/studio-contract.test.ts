import { beforeEach, describe, expect, mock, test } from "bun:test";

type Handler = (request: unknown) => unknown;
let requests: unknown[] = [];
let responder: Handler = () => {
  throw new Error("unexpected daemon request");
};

mock.module("../lib/daemon", () => ({
  daemonRequest: async (request: unknown) => {
    requests.push(request);
    return responder(request);
  },
  studioRequest: async (request: unknown) => {
    requests.push(request);
    return responder(request);
  },
}));

const studioRoute = await import("../app/api/studio/route");
const sessionsRoute = await import("../app/api/sessions/route");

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
      const response = await sessionsRoute.GET(
        new Request(`http://localhost/api/sessions?state=${state}&q=%20%20`),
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
    const response = await sessionsRoute.GET(
      new Request("http://localhost/api/sessions?state=deleted"),
    );
    expect(response.status).toBe(400);
    expect(requests).toHaveLength(0);
  });
});

describe("studio library API", () => {
  test("forwards state filters and clears an empty query", async () => {
    responder = () => libraryPage("archived");
    const response = await studioRoute.POST(
      studioPost({ op: "library_list", state: "archived", query: "   " }),
    );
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
      const response = await studioRoute.POST(
        studioPost({ op: "library_list", state, query: "alpha" }),
      );
      expect(response.status).toBe(200);
      expect(requests).toEqual([
        { op: "library_list", state, query: "alpha" },
      ]);
    }
    const invalidState = await studioRoute.POST(
      studioPost({ op: "library_list", state: "deleted" }),
    );
    expect(invalidState.status).toBe(400);
    const invalidField = await studioRoute.POST(
      studioPost({ op: "library_list", state: "active", command: "ls" }),
    );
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
    const response = await studioRoute.POST(
      studioPost({ op: "library_restore", sessions: ["terminal/alpha"] }),
    );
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
    const missingOrigin = await studioRoute.POST(
      studioPost(
        { op: "library_restore", sessions: ["terminal/alpha"] },
        { origin: "" },
      ),
    );
    expect(missingOrigin.status).toBe(403);
    const crossOrigin = await studioRoute.POST(
      studioPost(
        { op: "library_restore", sessions: ["terminal/alpha"] },
        { origin: "https://evil.example" },
      ),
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
        body: JSON.stringify({ op: "library_restore", sessions: ["terminal/alpha"] }),
      }),
    );
    expect(wrongType.status).toBe(415);
    for (const body of [
      { op: "library_restore", sessions: [] },
      { op: "library_restore", sessions: [""] },
      { op: "library_restore", sessions: ["terminal/alpha"], command: "rm -rf /" },
      { op: "library_purge", sessions: ["terminal/alpha"] },
      { op: "drive_offload", session: "terminal/alpha" },
    ]) {
      const response = await studioRoute.POST(studioPost(body));
      expect(response.status).toBe(400);
    }
    expect(requests).toHaveLength(0);
  });
});
