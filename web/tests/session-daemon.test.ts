import { afterEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { createServer, type Server, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { GET as sessionRoute } from "../app/api/session/route";
import { daemonRequest } from "../lib/daemon";
import { getSession } from "../lib/sivtr";

function daemonProtocolVersion(): number {
  const source = readFileSync(new URL("../lib/daemon.ts", import.meta.url), "utf8");
  const match = /PROTOCOL_VERSION(?:\s*:\s*\w+)?\s*=\s*(\d+)/.exec(source);
  if (!match) throw new Error("daemon.ts does not declare PROTOCOL_VERSION");
  return Number(match[1]);
}

const PROTOCOL_VERSION = daemonProtocolVersion();
const DAEMON_TOKEN = "test-daemon-token";
const originalHome = process.env.SIVTR_HOME;

type FakeDaemon = {
  home: string;
  requests: unknown[];
  respond: (next: unknown) => void;
  close: () => Promise<void>;
};

let daemon: FakeDaemon | null = null;

async function startFakeDaemon(response: unknown): Promise<FakeDaemon> {
  let current = response;
  const requests: unknown[] = [];
  const sockets = new Set<Socket>();
  const server: Server = createServer((socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
    socket.setEncoding("utf8");
    let buffer = "";
    socket.on("data", (chunk: string) => {
      buffer += chunk;
      const newline = buffer.indexOf("\n");
      if (newline < 0) return;
      const envelope = JSON.parse(buffer.slice(0, newline)) as { request?: unknown };
      requests.push(envelope.request);
      socket.end(`${JSON.stringify(current)}\n`);
    });
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => resolve());
  });
  const address = server.address();
  if (!address || typeof address === "string") {
    throw new Error("fake daemon did not bind a TCP port");
  }
  const home = await mkdtemp(join(tmpdir(), "sivtr-web-daemon-"));
  await writeFile(
    join(home, "daemon.json"),
    JSON.stringify({
      port: address.port,
      token: DAEMON_TOKEN,
      protocol_version: PROTOCOL_VERSION,
      transport: "tcp",
      socket: null,
    }),
  );
  process.env.SIVTR_HOME = home;
  return {
    home,
    requests,
    respond(next: unknown) {
      current = next;
    },
    async close() {
      for (const socket of sockets) socket.destroy();
      await new Promise<void>((resolve) => server.close(() => resolve()));
      await rm(home, { recursive: true, force: true });
    },
  };
}

function webSession(overrides: Record<string, unknown> = {}) {
  return {
    WebSession: {
      provider: "terminal",
      session_id: "history-bash",
      title: "history-bash",
      cwd: "/work/repo",
      started_at: "2026-12-01T10:00:00Z",
      ended_at: "2026-12-01T10:01:00Z",
      record_count: 3,
      library_state: "active",
      ...overrides,
    },
  };
}

afterEach(async () => {
  if (daemon) {
    await daemon.close();
    daemon = null;
  }
  if (originalHome === undefined) delete process.env.SIVTR_HOME;
  else process.env.SIVTR_HOME = originalHome;
});

describe("daemon WebSession response handling", () => {
  test("unwraps the real WebSession envelope and keeps the requested id", async () => {
    daemon = await startFakeDaemon(webSession());
    const session = await getSession("terminal/history-bash");
    expect(session).not.toBeNull();
    expect(session?.id).toBe("terminal/history-bash");
    expect(session?.provider).toBe("terminal");
    expect(session?.title).toBe("history-bash");
    expect(session?.records).toBe(3);
    expect(session?.libraryState).toBe("active");
    expect(daemon.requests).toEqual([
      { WebSession: { provider: "terminal", session_id: "history-bash" } },
    ]);
  });

  test("keeps native provider ids and canonical provider/session ids intact", async () => {
    daemon = await startFakeDaemon(webSession({ provider: "claude", session_id: "project/native-session" }));
    const nested = await getSession("claude/project/native-session");
    expect(nested?.id).toBe("claude/project/native-session");
    expect(nested?.provider).toBe("claude");

    const canonicalId = "11111111-2222-4333-8444-555555555555";
    daemon.respond(webSession({ provider: "claude", session_id: canonicalId }));
    const canonical = await getSession(`claude/${canonicalId}`);
    expect(canonical?.id).toBe(`claude/${canonicalId}`);
    expect(canonical?.provider).toBe("claude");
    expect(daemon.requests).toEqual([
      { WebSession: { provider: "claude", session_id: "project/native-session" } },
      { WebSession: { provider: "claude", session_id: canonicalId } },
    ]);
  });

  test("invalid session ids return null without contacting the daemon", async () => {
    daemon = await startFakeDaemon(webSession());
    for (const id of ["", "terminal", "terminal/", "/history-bash"]) {
      expect(await getSession(id)).toBeNull();
    }
    expect(daemon.requests).toEqual([]);
  });

  test("session API returns the real session id and 404 when absent", async () => {
    daemon = await startFakeDaemon(webSession());
    const found = await sessionRoute(
      new Request("http://localhost/api/session?id=terminal%2Fhistory-bash"),
    );
    expect(found.status).toBe(200);
    const body = await found.json() as {
      session: { id: string; provider: string; records: number };
    };
    expect(body.session.id).toBe("terminal/history-bash");
    expect(body.session.id).not.toBe("unknown/");
    expect(body.session.provider).toBe("terminal");
    expect(body.session.records).toBe(3);

    daemon.respond({ WebSession: null });
    const missing = await sessionRoute(
      new Request("http://localhost/api/session?id=terminal%2Fhistory-bash"),
    );
    expect(missing.status).toBe(404);
  });

  test("unwraps every daemon web response envelope", async () => {
    daemon = await startFakeDaemon(null);
    const cases: Array<[unknown, string, unknown]> = [
      ["WebStats", "WebStats", { activeDays: 1 }],
      [{ WebSessions: {} }, "WebSessions", { total: 0, rows: [] }],
      [
        { WebSession: { provider: "terminal", session_id: "history-bash" } },
        "WebSession",
        { provider: "terminal", session_id: "history-bash" },
      ],
      [{ WebSessionRecords: {} }, "WebSessionRecords", { total: 0, records: [] }],
      ["WebConfigRead", "WebJson", { text: "" }],
      [{ Studio: { request: { op: "views" } } }, "WebJson", []],
    ];
    for (const [request, key, payload] of cases) {
      daemon.respond({ [key]: payload });
      await expect(daemonRequest<unknown>(request)).resolves.toEqual(payload);
    }
  });

  test("malformed or mismatched WebSession responses fail explicitly", async () => {
    daemon = await startFakeDaemon({});
    await expect(getSession("terminal/history-bash")).rejects.toThrow(/unrecognized response/);

    daemon.respond("Ok");
    await expect(getSession("terminal/history-bash")).rejects.toThrow(/invalid response/);

    daemon.respond({ WebSession: "not-a-row" });
    await expect(getSession("terminal/history-bash")).rejects.toThrow(/invalid session payload/);

    daemon.respond({ WebSession: { provider: "terminal" } });
    await expect(getSession("terminal/history-bash")).rejects.toThrow(/without session_id/);

    daemon.respond({ WebSession: { session_id: "history-bash" } });
    await expect(getSession("terminal/history-bash")).rejects.toThrow(/without provider/);

    daemon.respond(webSession({ provider: "claude" }));
    await expect(getSession("terminal/history-bash")).rejects.toThrow(
      /instead of terminal\/history-bash/,
    );

    daemon.respond({ WebSession: {} });
    const invalid = await sessionRoute(
      new Request("http://localhost/api/session?id=terminal%2Fhistory-bash"),
    );
    expect(invalid.status).toBe(500);
    const errorBody = await invalid.json() as { error?: string; session?: unknown };
    expect(errorBody.session).toBeUndefined();
    expect(errorBody.error).not.toContain("unknown/");
    expect(errorBody.error).toMatch(/without provider/);

    daemon.respond({ Error: { message: "archive unavailable" } });
    await expect(getSession("terminal/history-bash")).rejects.toThrow("archive unavailable");
  });
});
