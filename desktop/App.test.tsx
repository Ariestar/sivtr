import { expect, open, test } from "nsh/test";

const stats = {
  activeDays: 4,
  sessions: 2,
  records: 18,
  workspaces: 1,
  secretFindings: 0,
  starredSessions: 1,
  totalDurationMs: 3_600_000,
  providers: [
    { key: "codex", sessions: 2, records: 18 },
    { key: "claude", sessions: 0, records: 0 },
  ],
  projects: [],
  usage: {
    inputTokens: 1200,
    outputTokens: 800,
    cacheReadTokens: 0,
    requests: 2,
    costMicrodollars: 0,
  },
};

const sessionsPage = {
  total: 2,
  rows: [
    {
      provider: "codex",
      session_id: "demo",
      title: "Fix the overview",
      cwd: "/home/dev/demo/app",
      started_at: "2026-12-19T10:00:00Z",
      ended_at: "2026-12-19T10:20:00Z",
      record_count: 12,
      starred: true,
      size: 2048,
      input_tokens: 1000,
      output_tokens: 500,
      cache_read_tokens: 0,
      library_state: "active",
    },
    {
      provider: "claude",
      session_id: "second",
      title: "Review the patch",
      cwd: "/home/dev/demo/app",
      started_at: "2026-12-18T10:00:00Z",
      ended_at: "2026-12-18T10:30:00Z",
      record_count: 6,
      starred: false,
      size: 1024,
      input_tokens: 200,
      output_tokens: 300,
      cache_read_tokens: 0,
      library_state: "active",
    },
  ],
  workspaces: [{ key: "/home/dev/demo/app", sessions: 2, records: 18 }],
  providers: [{ key: "codex", sessions: 2, records: 18 }],
};

const cloudStatus = {
  generation: 7,
  local_sessions: 2,
  remote_sessions: 2,
  missing: [],
  changed: [],
  remote: "s3://bucket/sivtr/dev",
  device_id: "device-1",
  created_at: "2026-12-19T10:00:00Z",
};

const RECORD_BLOB =
  "hah3b3JrX3JlZqxjb2RleC9kZW1vLzGldGl0bGWqRmlyc3QgdHVybqR0aW1lgapzdGFydGVkX2F0tDIwMjYtMTItMTlUMTA6MDA6MDBapnN0YXR1c4Knb3V0Y29tZaljb21wbGV0ZWSpZXhpdF9jb2RlAKVwYXJ0c5GGo3NlcQCrb2NjdXJyZWRfYXS0MjAyNi0xMi0xOVQxMDowMDowMFqka2luZKdtZXNzYWdlpHJvbGWkdXNlcqdjb250ZW50sUluc3BlY3QgdGhlIHBhdGNopnN0YXR1c6Rkb25l";

function fakeBackend() {
  return async (requestJson: string): Promise<string> => {
    const request: unknown = JSON.parse(requestJson);
    if (request === "WebStats") return JSON.stringify(stats);
    if (request === "WebCapabilities") return JSON.stringify([]);
    if (typeof request === "object" && request !== null && "WebSessions" in request) {
      return JSON.stringify(sessionsPage);
    }
    if (typeof request === "object" && request !== null && "WebSession" in request) {
      const target = (request as { WebSession: { provider: string; session_id: string } })
        .WebSession;
      return JSON.stringify(
        sessionsPage.rows.find(
          (row) => row.provider === target.provider && row.session_id === target.session_id,
        ) ?? null,
      );
    }
    if (typeof request === "object" && request !== null && "WebSessionAttachments" in request) {
      return JSON.stringify([]);
    }
    if (typeof request === "object" && request !== null && "WebSessionRecords" in request) {
      return JSON.stringify({
        total: 1,
        records: [{ idx: 0, blob: RECORD_BLOB }],
      });
    }
    if (typeof request === "object" && request !== null && "WebCloudStatus" in request) {
      return JSON.stringify(cloudStatus);
    }
    if (typeof request === "object" && request !== null && "WebCloudSync" in request) {
      return JSON.stringify({ generation: 9 });
    }
    throw new Error(`unexpected daemon request: ${requestJson}`);
  };
}

const modules = {
  "sivtr-native": {
    "Backend.request": fakeBackend(),
  },
};

test("overview renders real stats, sessions and cloud status", async () => {
  const app = await open("./App.tsx", {
    width: 1280,
    height: 820,
    modules,
  });
  await app.waitFor("text:Recent sessions");
  const texts = app.texts();
  expect(texts).toContain("Overview");
  expect(texts).toContain("SESSIONS");
  expect(texts).toContain("Fix the overview");
  expect(texts).toContain("Review the patch");
  expect(texts).toContain("codex");
  expect(texts).toContain("codex · home/dev/demo/app · 12 records");
  expect(texts.join("\n")).not.toContain("SIV-DEMO · codex");
  expect(texts).toContain("IN SYNC");
  expect(texts).toContain("7");
});

test("overview session opens the session route and library nav works", async () => {
  const app = await open("./App.tsx", {
    width: 1280,
    height: 820,
    modules,
  });
  await app.waitFor("text:Recent sessions");
  await app.press("id:session-row-codex/demo");
  await app.waitFor("text:Conversation");
  const sessionTexts = app.texts();
  expect(sessionTexts).toContain("Fix the overview");
  expect(sessionTexts).toContain("First turn");
  expect(sessionTexts).toContain("Provenance");
  expect(sessionTexts).toContain("Sharing");
  expect(sessionTexts).toContain("Local storage");
  await app.press("id:nav-library");
  await app.waitFor("id:library-screen");
  await app.waitFor("text:All sessions");
  expect(app.texts()).toContain("Library");
  expect(app.texts()).toContain("Fix the overview");
  expect(app.texts()).toContain("Review the patch");
});

test("sync button posts to the local API and reports the generation", async () => {
  const app = await open("./App.tsx", {
    width: 1280,
    height: 820,
    modules,
  });
  await app.waitFor("text:Recent sessions");
  await app.press("id:sync-button");
  await app.waitFor("text:Generation 9");
  expect(app.texts()).toContain("Generation 9");
});

test("narrow windows use horizontal mobile navigation", async () => {
  const app = await open("./App.tsx", {
    width: 390,
    height: 844,
    modules,
  });
  await app.waitFor("text:Recent sessions");
  expect(app.texts()).toContain("Overview");
  expect(app.texts()).toContain("SIV-DEMO · codex · home/dev/demo/app · 12 records");
  await app.press("id:mobile-nav-library");
  await app.waitFor("id:library-screen");
  await app.waitFor("text:All workspaces");
  expect(app.texts()).toContain("Fix the overview");
  await app.press("id:library-session-codex/demo");
  await app.waitFor("text:Conversation");
  expect(app.texts()).toContain("First turn");
});
