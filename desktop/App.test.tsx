import { expect, open, test } from "nsh/test";

const stats = {
  activeDays: 4,
  sessions: 4,
  records: 22,
  workspaces: 2,
  secretFindings: 0,
  starredSessions: 1,
  totalDurationMs: 3_600_000,
  providers: [
    { key: "codex", sessions: 2, records: 15 },
    { key: "claude", sessions: 2, records: 7 },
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

const allRows = [
  {
    provider: "codex",
    session_id: "demo",
    source_path: "/home/dev/.codex/sessions/demo.jsonl",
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
    source_path: "/home/dev/.claude/sessions/second.jsonl",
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
  {
    provider: "codex",
    session_id: "old",
    source_path: "/home/dev/.codex/sessions/old.jsonl",
    title: "Archive old run",
    cwd: "/home/dev/demo/old",
    started_at: "2026-12-17T08:00:00Z",
    ended_at: "2026-12-17T08:10:00Z",
    record_count: 3,
    starred: false,
    size: 512,
    input_tokens: 0,
    output_tokens: 0,
    cache_read_tokens: 0,
    library_state: "archived",
  },
  {
    provider: "claude",
    session_id: "gone",
    source_path: "/home/dev/.claude/sessions/gone.jsonl",
    title: "Trashed trial",
    cwd: "/home/dev/demo/old",
    started_at: "2026-12-16T08:00:00Z",
    ended_at: "2026-12-16T08:05:00Z",
    record_count: 1,
    starred: false,
    size: 256,
    input_tokens: 0,
    output_tokens: 0,
    cache_read_tokens: 0,
    library_state: "trashed",
  },
];

const workspaces = [
  { key: "/home/dev/demo/app", sessions: 2, records: 18 },
  { key: "/home/dev/demo/old", sessions: 1, records: 3 },
];

const providers = [
  { key: "codex", sessions: 2, records: 15 },
  { key: "claude", sessions: 2, records: 7 },
];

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

function fixture() {
  const calls: unknown[] = [];
  const rows = allRows.map((row) => ({ ...row }));
  const offloaded = new Set<string>();

  const backend = async (requestJson: string): Promise<string> => {
    const request = JSON.parse(requestJson) as unknown;
    calls.push(request);
    if (request === "WebStats") return JSON.stringify(stats);
    if (request === "WebCapabilities") return JSON.stringify([]);
    if (typeof request === "object" && request !== null) {
      const record = request as Record<string, unknown>;
      if ("WebSessions" in record) {
        const query = record.WebSessions as Record<string, unknown>;
        const state = typeof query.state === "string" ? query.state : "active";
        const filtered = rows.filter((row) => {
          if (offloaded.has(`${row.provider}/${row.session_id}`)) return false;
          if (state !== "all" && row.library_state !== state) return false;
          if (typeof query.provider === "string" && query.provider && row.provider !== query.provider) return false;
          if (typeof query.workspace === "string" && query.workspace && row.cwd !== query.workspace) return false;
          if (typeof query.query === "string" && query.query) {
            const needle = query.query.toLowerCase();
            if (!`${row.title} ${row.cwd}`.toLowerCase().includes(needle)) return false;
          }
          return true;
        });
        const offset = Number(query.offset ?? 0);
        const limit = query.limit ? Number(query.limit) : filtered.length;
        return JSON.stringify({
          total: filtered.length,
          rows: filtered.slice(offset, offset + limit),
          workspaces,
          providers,
        });
      }
      if ("WebSession" in record) {
        const target = record.WebSession as { provider: string; session_id: string };
        return JSON.stringify(
          rows.find(
            (row) => row.provider === target.provider && row.session_id === target.session_id,
          ) ?? null,
        );
      }
      if ("WebSessionAttachments" in record) return JSON.stringify([]);
      if ("WebSessionRecords" in record) {
        return JSON.stringify({
          total: 1,
          records: [{ idx: 0, blob: RECORD_BLOB }],
        });
      }
      if ("WebSessionOffload" in record) {
        const target = record.WebSessionOffload as { provider: string; session_id: string };
        const id = `${target.provider}/${target.session_id}`;
        offloaded.add(id);
        return JSON.stringify({ offloaded: { size_bytes: 2048 } });
      }
      if ("WebCloudStatus" in record) return JSON.stringify(cloudStatus);
      if ("WebCloudSync" in record) return JSON.stringify({ generation: 9 });
      if ("Studio" in record) {
        const payload = (record.Studio as { request: Record<string, unknown> }).request;
        if (payload.op === "library_restore") {
          const sessions = (payload.sessions as string[]) ?? [];
          for (const row of rows) {
            if (sessions.includes(`${row.provider}/${row.session_id}`)) {
              row.library_state = "active";
            }
          }
          return JSON.stringify({
            op: "library_restore",
            state: "active",
            audit: 1,
            changed: sessions.map((session) => ({
              session,
              global_id: `g:${session}`,
              before: "archived",
              after: "active",
            })),
            unchanged: [],
          });
        }
      }
    }
    throw new Error(`unexpected daemon request: ${requestJson}`);
  };

  return { calls, modules: { "sivtr-native": { "Backend.request": backend } } };
}

test("opens on the library with native sidebar, facets and master-detail reader", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:library-screen");
  await app.waitFor("text:First turn");

  const listBox = app.layout("id:library-list");
  const readerBox = app.layout("id:session-reader");
  expect(listBox?.width ?? 0).toBeGreaterThan(200);
  expect(listBox?.height ?? 0).toBeGreaterThan(400);
  expect(readerBox?.width ?? 0).toBeGreaterThan(300);
  expect(readerBox?.height ?? 0).toBeGreaterThan(400);
  expect(readerBox?.x ?? 0).toBeGreaterThanOrEqual((listBox?.x ?? 0) + (listBox?.width ?? 0));
  expect(app.layout("id:app-sidebar")?.height ?? 0).toBeGreaterThan(600);
  expect(
    app.viewStyle("id:app-sidebar")?.backgroundColor?.toLowerCase().startsWith("#f3f3f1"),
  ).toBe(true);

  expect(app.shows("id:nav-studio")).toBe(false);
  expect(app.shows("id:app-sidebar")).toBe(true);
  expect(app.shows("id:nav-library")).toBe(true);
  const texts = app.texts();
  expect(texts).not.toContain("Overview");
  expect(texts).not.toContain("true");
  expect(texts).toContain("All sessions");
  expect(texts).toContain("Archived");
  expect(texts).toContain("Trashed");
  expect(texts).toContain("Workspaces");
  expect(texts).toContain("Providers");
  expect(texts).toContain("Shares");
  expect(texts).toContain("Cloud");
  expect(texts).toContain("Settings");
  expect(texts).toContain("2 sessions");
  expect(texts).toContain("Fix the overview");
  expect(texts).toContain("Review the patch");
  expect(texts.join("\n")).toContain("SIV-DEMO · codex");
  expect(texts).toContain("Inspect the patch");
  expect(texts).toContain("In sync");
  expect(texts).toContain("Open Studio");
  expect(texts).toContain("Conversation");
  expect(texts).toContain("Details");

  expect(app.accessibility("id:library-session-codex/demo")?.selected).toBe(true);
  await app.press("id:library-session-claude/second");
  await app.waitUntil(() => app.texts().join("\n").includes("SIV-SECOND · claude"));
  expect(app.accessibility("id:library-session-claude/second")?.selected).toBe(true);
  expect(app.accessibility("id:library-session-codex/demo")?.selected).toBe(false);
  expect(app.texts()).toContain("Review the patch");

  await app.press("text:Details");
  await app.waitFor("text:managed / server-decrypted");
  const details = app.texts();
  expect(details).toContain("Provenance");
  expect(details).toContain("Sharing");
  expect(details).toContain("Local storage");
  expect(details).toContain("/home/dev/.claude/sessions/second.jsonl");

  await app.press("text:Conversation");
  await app.waitFor("text:Inspect the patch");
});

test("sidebar facets filter the library, and context menu copies, restores and offloads", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, platform: "windows", modules });
  await app.waitFor("text:First turn");

  expect(app.shows("id:workspace-/home/dev/demo/app")).toBe(true);
  await app.press("id:section-workspaces");
  await app.waitFor("id:workspace-/home/dev/demo/app", { state: "gone" });
  await app.press("id:section-workspaces");
  await app.waitFor("id:workspace-/home/dev/demo/app");

  await app.press("id:workspace-/home/dev/demo/app");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebSessions" in call &&
        (call as { WebSessions: { workspace: string | null } }).WebSessions.workspace ===
          "/home/dev/demo/app",
    ),
  );
  await app.waitFor("text:Review the patch");
  expect(app.accessibility("id:workspace-/home/dev/demo/app")?.selected).toBe(true);
  expect(app.accessibility("id:workspace-all")?.selected).toBe(false);
  await app.press("label:Remove filter home/dev/demo/app");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebSessions" in call &&
        (call as { WebSessions: { workspace: string | null } }).WebSessions.workspace === null,
    ),
  );

  // Archived filter + context menu restore.
  await app.press("id:nav-archived");
  await app.waitFor("text:Archive old run");
  expect(app.accessibility("id:nav-archived")?.selected).toBe(true);
  expect(app.accessibility("id:nav-library")?.selected).toBe(false);
  await app.rightClick("id:library-session-codex/old");
  await app.waitFor("text:Restore");
  await app.press("text:Restore");
  await app.waitFor("text:Restored Archive old run");
  await app.waitFor("id:library-session-codex/old", { state: "gone" });
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "Studio" in call &&
        (call as { Studio: { request: { op: string } } }).Studio.request.op ===
          "library_restore",
    ),
  ).toBe(true);

  // Back to active sessions and the session context menu copy actions.
  await app.press("id:nav-library");
  await app.waitFor("text:Fix the overview");
  await app.rightClick("id:library-session-codex/demo");
  await app.waitFor("text:Copy session ID");
  await app.press("text:Copy session ID");
  await app.waitFor("text:Session ID copied");
  expect(app.clipboard()).toBe("codex/demo");

  await app.rightClick("id:library-session-codex/demo");
  await app.waitFor("text:Copy source path");
  await app.press("text:Copy source path");
  await app.waitFor("text:Source path copied");
  expect(app.clipboard()).toBe("/home/dev/.codex/sessions/demo.jsonl");

  // Remove local copy asks for confirmation, then refreshes the list.
  await app.rightClick("id:library-session-codex/demo");
  await app.waitFor("text:Remove local copy");
  await app.press("text:Remove local copy");
  await app.waitFor("text:Remove local copy?");
  await app.press("text:Remove local copy");
  await app.waitFor("text:Removed from local archive (2 KB)");
  await app.waitFor("id:library-session-codex/demo", { state: "gone" });
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebSessionOffload" in call,
    ),
  ).toBe(true);
  await app.waitUntil(() => app.texts().join("\n").includes("SIV-SECOND · claude"));
});

test("command palette, shortcuts, search and the sync popover drive the shell", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("text:First turn");

  // Command palette navigation.
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-goto-shares");
  const paletteTexts = app.texts();
  expect(paletteTexts).toContain("Go to Library");
  expect(paletteTexts).toContain("Go to Shares");
  expect(paletteTexts).toContain("Open Selected in Studio");
  expect(paletteTexts).toContain("Sync Now");
  await app.press("id:palette-item-goto-shares");
  await app.waitFor("id:shares-screen");
  await app.waitFor("text:No shares yet");

  await app.keyboard.press("mod+,");
  await app.waitFor("id:settings-screen");
  await app.keyboard.press("mod+1");
  await app.waitFor("id:library-screen");

  // Sidebar shortcut toggles the resizable sidebar.
  await app.waitFor("label:Hide sidebar");
  await app.keyboard.press("mod+b");
  await app.waitFor("label:Show sidebar");
  await app.press("id:sidebar-toggle");
  await app.waitFor("label:Hide sidebar");

  // Search field commits a query and filters the list.
  await app.type("id:library-search", "patch");
  await app.submit("id:library-search");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebSessions" in call &&
        (call as { WebSessions: { query: string | null } }).WebSessions.query === "patch",
    ),
  );
  await app.waitUntil(() => !app.texts().includes("Fix the overview"));
  expect(app.texts()).toContain("Review the patch");
  await app.press("id:library-search-clear");
  await app.waitFor("text:Fix the overview");

  // Sync status control opens a popover with queue details and syncs.
  await app.press("id:cloud-chip");
  await app.waitFor("text:Cloud sync");
  const popoverTexts = app.texts();
  expect(popoverTexts).toContain("Changed locally");
  expect(popoverTexts).toContain("Generation");
  await app.press("id:sync-button");
  await app.waitFor("text:Generation 9");
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebCloudSync" in call,
    ),
  ).toBe(true);

  // mod+e opens the selected session in Studio.
  await app.keyboard.press("mod+e");
  await app.waitFor("id:studio-screen");
  await app.keyboard.press("mod+1");
  await app.waitFor("id:library-screen");

  // The command palette filters as the user types and applies appearance.
  await app.keyboard.press("mod+k");
  await app.waitFor("id:palette-item-goto-library");
  await app.type("label:Search commands", "dark");
  await app.waitFor("id:palette-item-appearance-dark");
  await app.press("id:palette-item-appearance-dark");
  await app.waitUntil(() => !app.shows("id:palette-item-appearance-dark"));
  expect(app.viewStyle("id:app-shell")?.backgroundColor?.toLowerCase().startsWith("#161615")).toBe(
    true,
  );
});

test("narrow windows use the library list, session route with back and bottom navigation", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 390, height: 844, modules });
  await app.waitFor("id:library-screen");
  expect(app.shows("id:app-sidebar")).toBe(false);
  expect(app.shows("id:mobile-nav-library")).toBe(true);
  expect(app.shows("id:mobile-nav-shares")).toBe(true);
  expect(app.shows("id:mobile-nav-cloud")).toBe(true);
  expect(app.shows("id:mobile-nav-settings")).toBe(true);
  await app.waitFor("text:All workspaces");
  await app.waitFor("text:Fix the overview");
  expect(app.texts()).not.toContain("Overview");
  expect(app.texts()).toContain("Review the patch");

  await app.press("id:library-session-codex/demo");
  await app.waitFor("id:session-screen");
  await app.waitFor("text:Conversation");
  await app.waitFor("text:Inspect the patch");
  expect(app.shows("id:library-screen")).toBe(false);
  await app.press("text:Details");
  await app.waitFor("text:managed / server-decrypted");
  await app.press("id:session-back");
  await app.waitFor("id:library-screen");

  await app.press("id:mobile-nav-cloud");
  await app.waitFor("id:cloud-screen");
  await app.waitFor("text:Cloud library");
  await app.press("id:mobile-nav-shares");
  await app.waitFor("id:shares-screen");
  await app.press("id:mobile-nav-settings");
  await app.waitFor("id:settings-screen");
});


test("library rows support keyboard selection and Studio activation", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", {
    width: 1280,
    height: 820,
    platform: "macos",
    modules,
  });
  await app.waitFor("text:First turn");

  await app.press("id:library-session-codex/demo");
  await app.keyboard.press("down");
  await app.waitUntil(() => app.texts().join("\n").includes("SIV-SECOND · claude"));
  expect(app.accessibility("id:library-session-claude/second")?.selected).toBe(true);

  await app.keyboard.press("up");
  await app.waitUntil(() => app.texts().join("\n").includes("SIV-DEMO · codex"));
  expect(app.accessibility("id:library-session-codex/demo")?.selected).toBe(true);

  await app.keyboard.press("enter");
  await app.waitFor("id:studio-screen");
});

function findMenuItem(items: unknown, label: string): Record<string, unknown> | null {
  if (!Array.isArray(items)) return null;
  for (const item of items) {
    if (!item || typeof item !== "object") continue;
    const record = item as Record<string, unknown>;
    if (record.label === label) return record;
    const nested = findMenuItem(record.submenu, label);
    if (nested) return nested;
  }
  return null;
}

test("native application menu exposes shell commands and follows sidebar state", async () => {
  let menus: unknown = null;
  const { modules } = fixture();
  const app = await open("./App.tsx", {
    width: 1280,
    height: 820,
    platform: "windows",
    modules: {
      ...modules,
      "nsh/desktop": {
        "Menu.setApplicationMenu": (items: unknown) => {
          menus = items;
        },
      },
    },
  });
  await app.waitFor("text:First turn");
  await app.waitUntil(() => menus !== null);
  expect(findMenuItem(menus, "File")).toBeTruthy();
  expect(findMenuItem(menus, "Edit")).toBeTruthy();
  expect(findMenuItem(menus, "View")).toBeTruthy();
  expect(findMenuItem(menus, "Session")).toBeTruthy();
  expect(findMenuItem(menus, "Command Palette…")?.shortcut).toBe("mod+k");
  expect(findMenuItem(menus, "Sync Now")?.shortcut).toBe("mod+shift+s");
  expect(findMenuItem(menus, "Open Selected in Studio")?.shortcut).toBe("mod+e");
  expect(findMenuItem(menus, "Toggle Sidebar")?.checked).toBe(true);
  expect(findMenuItem(menus, "Appearance")).toBeTruthy();

  await app.keyboard.press("mod+b");
  await app.waitUntil(() => findMenuItem(menus, "Toggle Sidebar")?.checked === false);
});
