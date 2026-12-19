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

const sessionRows = [
  {
    provider: "codex",
    session_id: "demo",
    source_path: "/home/dev/.codex/sessions/demo.jsonl",
    title: "Fix the overview",
    cwd: "/home/dev/demo/app",
    project: "demo",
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
    project: "demo",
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
];

const capabilities = [
  {
    id: "cap-web-abc",
    direction: "outgoing",
    transport: "hosted",
    name: "demo",
    scope: "session:demo",
    target: "https://share.example/demo",
    status: "active",
    expires_at: "2026-12-26T10:00:00Z",
    created_at: "2026-12-19T10:00:00Z",
    size_bytes: 2048,
    revision: 1,
    updated_at: null,
    live: true,
    fixed_snapshot: false,
    include_attachments: true,
  },
];

const cloudStatus = {
  generation: 7,
  local_sessions: 2,
  remote_sessions: 4,
  missing: ["codex/missing"],
  changed: ["codex/demo"],
  remote: "s3://bucket/sivtr/dev",
  device_id: "device-1",
  created_at: "2026-12-19T10:00:00Z",
  logical_bytes: 4096,
  stored_bytes: 2048,
  unique_chunks: 3,
};

const systemInfo = {
  home: "/home/dev/.sivtr",
  archiveDb: "/home/dev/.sivtr/cache/archive.db",
  archiveBytes: 4096,
  configPath: "/home/dev/.sivtr/config.toml",
  cloudConfigPath: "/home/dev/.sivtr/cloud.toml",
  hasConfig: true,
  hasCloud: true,
  s3: {
    region: null,
    endpoint: null,
    hasAccessKey: false,
    hasSecretKey: false,
    hasSessionToken: false,
  },
  cloudSettings: {
    credentialProfile: null,
    s3Region: null,
    s3Endpoint: null,
  },
  stats: { records: 18, workspaces: 1 },
};

const storageReport = {
  home: "/home/dev/.sivtr",
  total_bytes: 8192,
  reclaimable_bytes: 1024,
  archive: { database_bytes: 4096, reclaimable_bytes: 512 },
  cache: { bm25_bytes: 1024, listing_bytes: 512 },
  offloaded_sessions: [
    {
      provider: "codex",
      session_id: "retired",
      title: "Retired session",
      size_bytes: 2048,
      offloaded_at: "2026-12-18T10:00:00Z",
    },
  ],
};

const decodedRecords: Record<string, unknown> = {
  "rec-0": {
    work_ref: "codex/demo/0",
    title: "First turn",
    time: { started_at: "2026-12-19T10:00:00Z" },
    status: { outcome: "completed", exit_code: 0 },
    parts: [
      {
        seq: 0,
        occurred_at: "2026-12-19T10:00:00Z",
        kind: "message",
        role: "user",
        content: "Inspect the patch",
        status: "done",
      },
      {
        seq: 1,
        occurred_at: "2026-12-19T10:00:01Z",
        kind: "action",
        actor: "agent",
        target: { Tool: { name: "bash" } },
        input: "ls",
        output: "a.rs",
        status: "completed",
        exit_code: 0,
      },
    ],
  },
  "rec-1": {
    work_ref: "codex/demo/1",
    title: "Second turn",
    time: { started_at: "2026-12-19T10:01:00Z" },
    status: "completed",
    parts: [],
  },
};

function utf8Bytes(text: string): number[] {
  const bytes: number[] = [];
  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    if (code < 0x80) bytes.push(code);
    else if (code < 0x800) {
      bytes.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
    } else {
      bytes.push(
        0xe0 | (code >> 12),
        0x80 | ((code >> 6) & 0x3f),
        0x80 | (code & 0x3f),
      );
    }
  }
  return bytes;
}

function packMsgpack(value: unknown): number[] {
  if (value === null || value === undefined) return [0xc0];
  if (typeof value === "boolean") return [value ? 0xc3 : 0xc2];
  if (typeof value === "number") {
    if (Number.isInteger(value) && value >= 0 && value <= 127) return [value];
    if (Number.isInteger(value) && value >= 0 && value <= 255) return [0xcc, value];
    throw new Error("unsupported number in test fixture");
  }
  if (typeof value === "string") {
    const bytes = utf8Bytes(value);
    if (bytes.length <= 31) return [0xa0 | bytes.length, ...bytes];
    if (bytes.length <= 255) return [0xd9, bytes.length, ...bytes];
    return [0xda, (bytes.length >> 8) & 0xff, bytes.length & 0xff, ...bytes];
  }
  if (Array.isArray(value)) {
    if (value.length > 15) throw new Error("test fixture array too long");
    const out = [0x90 | value.length];
    for (const item of value) out.push(...packMsgpack(item));
    return out;
  }
  if (typeof value === "object") {
    const record = value as Record<string, unknown>;
    const keys = Object.keys(record);
    if (keys.length > 15) throw new Error("test fixture map too large");
    const out = [0x80 | keys.length];
    for (const key of keys) {
      out.push(...packMsgpack(key));
      out.push(...packMsgpack(record[key]));
    }
    return out;
  }
  throw new Error("unsupported msgpack value in test fixture");
}

function msgpackBase64(value: unknown): string {
  let binary = "";
  for (const byte of packMsgpack(value)) binary += String.fromCharCode(byte);
  return btoa(binary);
}

const recordFixtures = [
  { idx: 0, blob: msgpackBase64(decodedRecords["rec-0"]) },
  { idx: 1, blob: msgpackBase64(decodedRecords["rec-1"]) },
];

function fixture(options: { cloud?: unknown } = {}) {
  const calls: unknown[] = [];
  const state = { configured: false, configText: "" };
  const cloudSnapshot = "cloud" in options ? options.cloud : cloudStatus;

  const backend = async (requestJson: string): Promise<string> => {
    const request = JSON.parse(requestJson) as unknown;
    calls.push(request);
    if (request === "WebStats") return JSON.stringify(stats);
    if (request === "WebSystem") return JSON.stringify(systemInfo);
    if (request === "WebStorage") return JSON.stringify(storageReport);
    if (request === "WebConfigRead") return JSON.stringify({ text: state.configText });
    if (request === "WebCapabilities") return JSON.stringify(capabilities);
    if (typeof request === "object" && request !== null) {
      const record = request as Record<string, unknown>;
      if ("WebCredentialsStatus" in record) {
        const status = record.WebCredentialsStatus as { profile: string };
        return JSON.stringify({ profile: status.profile, configured: state.configured });
      }
      if ("WebSessions" in record) {
        const query = record.WebSessions as Record<string, unknown>;
        const rows = sessionRows.filter((row) => {
          if (query.provider && row.provider !== query.provider) return false;
          if (query.workspace && row.cwd !== query.workspace) return false;
          if (typeof query.query === "string" && query.query) {
            const needle = query.query.toLowerCase();
            if (!`${row.title} ${row.cwd}`.toLowerCase().includes(needle)) return false;
          }
          return true;
        });
        return JSON.stringify({
          total: rows.length,
          rows: rows.slice(Number(query.offset ?? 0), Number(query.offset ?? 0) + (query.limit ? Number(query.limit) : rows.length)),
          workspaces: [{ key: "/home/dev/demo/app", sessions: 2, records: 18 }],
          providers: [{ key: "codex", sessions: 2, records: 18 }],
        });
      }
      if ("WebSession" in record) {
        const target = record.WebSession as { provider: string; session_id: string };
        return JSON.stringify(
          sessionRows.find(
            (row) => row.provider === target.provider && row.session_id === target.session_id,
          ) ?? null,
        );
      }
      if ("WebSessionAttachments" in record) return JSON.stringify([]);
      if ("WebSessionRecords" in record) {
        const page = record.WebSessionRecords as { offset: number; limit: number };
        return JSON.stringify({
          total: recordFixtures.length,
          records: recordFixtures.slice(page.offset, page.offset + page.limit),
        });
      }
      if ("WebCloudStatus" in record) return JSON.stringify(cloudSnapshot);
      if ("WebCloudSync" in record) {
        return JSON.stringify({
          generation: 9,
          pushed: { sessions_written: 1 },
          pulled: { sessions_added: 2 },
        });
      }
      if ("WebCapabilities" in record) return JSON.stringify(capabilities);
      if ("WebHostedShareCreate" in record) {
        return JSON.stringify({
          capability_id: "cap-web-new",
          url: "https://share.example/new",
          mode: "hosted",
          expires_at: "2026-12-26T10:00:00Z",
        });
      }
      if ("WebCapabilityCreate" in record) {
        return JSON.stringify({ capability_id: "cap-dev-new", expires_at: null });
      }
      if ("WebCapabilityRevoke" in record) {
        const revoke = record.WebCapabilityRevoke as { id: string };
        return JSON.stringify({ revoked: revoke.id });
      }
      if ("WebConfigWrite" in record) {
        state.configText = (record.WebConfigWrite as { text: string }).text;
        return JSON.stringify({ saved: true });
      }
      if ("WebCredentialsSet" in record) {
        state.configured = true;
        const set = record.WebCredentialsSet as { profile: string };
        return JSON.stringify({ profile: set.profile, configured: true });
      }
      if ("WebCredentialsDelete" in record) {
        state.configured = false;
        const del = record.WebCredentialsDelete as { profile: string };
        return JSON.stringify({ profile: del.profile, configured: false });
      }
      if ("WebStorageAction" in record) return JSON.stringify({ ok: true });
      if ("WebSessionRestore" in record) return JSON.stringify({ restored: true });
    }
    throw new Error(`unexpected daemon request: ${requestJson}`);
  };

  const modules = {
    "sivtr-native": {
      "Backend.request": backend,
    },
  };

  return { calls, state, modules };
}

test("library renders sessions, honors workspace filters and updates the session reader", async () => {
  const { calls, modules } = fixture();
  const app = await open("../../App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:library-screen");
  await app.waitFor("text:All sessions");
  expect(app.texts()).toContain("Fix the overview");
  expect(app.texts()).toContain("Review the patch");
  expect(app.texts()).toContain("2 sessions");
  expect(app.texts()).toContain("Workspaces");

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
  expect(app.texts().join("\n")).toContain("home/dev/demo/app");
  const beforeClear = calls.length;
  await app.press("label:Remove filter home/dev/demo/app");
  await app.waitUntil(() =>
    calls
      .slice(beforeClear)
      .some(
        (call) =>
          typeof call === "object" &&
          call !== null &&
          "WebSessions" in call &&
          (call as { WebSessions: { workspace: string | null } }).WebSessions.workspace ===
            null,
      ),
  );

  // Master-detail auto-selects the first session in the reader pane.
  await app.waitFor("text:Conversation");
  await app.waitFor("text:First turn");
  expect(app.texts()).toContain("Open Studio");
  expect(app.texts()).toContain("Inspect the patch");

  // Message parts read as prose by default and still collapse on press.
  await app.press("label:User message");
  await app.waitFor("text:Inspect the patch", { state: "gone" });
  await app.press("label:User message");
  await app.waitFor("text:Inspect the patch");

  // Provenance, sharing and local storage live in the Details tab.
  await app.press("text:Details");
  await app.waitFor("text:managed / server-decrypted");
  expect(app.texts()).toContain("Provenance");
  expect(app.texts()).toContain("Sharing");
  expect(app.texts()).toContain("Local storage");

  await app.press("text:Create share");
  await app.waitFor("text:Link lifetime");
  await app.press("text:Create");
  await app.waitFor("text:Read-only link copied");
  expect(app.clipboard()).toBe("https://share.example/new");
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebHostedShareCreate" in call,
    ),
  ).toBe(true);

  // Selecting another row updates the reader in place.
  await app.press("id:library-session-claude/second");
  await app.waitUntil(() => app.texts().join("\n").includes("SIV-SECOND · claude"));
  await app.waitFor("text:Conversation");
});

test("shares screen lists and revokes a hosted capability", async () => {
  const { calls, modules } = fixture();
  const app = await open("../../App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:library-screen");
  await app.press("id:nav-shares");
  await app.waitFor("text:cap-web-abc");
  expect(app.texts()).toContain("Shares");
  expect(app.texts()).toContain("active");
  expect(app.texts()).toContain("1 active");
  expect(app.texts()).toContain("https://share.example/demo");

  await app.press("label:Revoke");
  await app.waitFor("text:Revoked");
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebCapabilityRevoke" in call,
    ),
  ).toBe(true);
});

test("cloud screen shows queue details and syncs with the daemon", async () => {
  const { calls, modules } = fixture();
  const app = await open("../../App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:library-screen");
  await app.press("id:nav-cloud");
  await app.waitFor("text:Cloud library");
  await app.waitFor("text:Connection");
  expect(app.texts()).toContain("Queue");
  expect(app.texts()).toContain("AES-256-GCM");
  expect(app.texts()).toContain("Fix the overview");
  expect(app.texts()).toContain("s3://bucket/sivtr/dev");

  await app.press("label:Copy remote path");
  await app.waitFor("text:Remote path copied");
  expect(app.clipboard()).toBe("s3://bucket/sivtr/dev");

  await app.press("text:Sync now");
  await app.waitFor("text:Synced 1 uploaded, 2 pulled");
  expect(
    calls.some(
      (call) => typeof call === "object" && call !== null && "WebCloudSync" in call,
    ),
  ).toBe(true);
});

test("cloud disconnected state shows the setup command and retry", async () => {
  const { calls, modules } = fixture({ cloud: null });
  const app = await open("../../App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:library-screen");
  await app.press("id:nav-cloud");
  await app.waitFor("text:This device is local-only");
  expect(app.texts()).toContain("NOT CONNECTED");
  expect(app.texts()).toContain(
    "sivtr sync init --remote file:///path/to/sivtr-cloud",
  );

  await app.press("label:Copy command");
  await app.waitFor("text:Command copied");
  expect(app.clipboard()).toBe(
    "sivtr sync init --remote file:///path/to/sivtr-cloud",
  );

  const beforeRetry = calls.length;
  await app.press("text:Retry");
  await app.waitUntil(
    () =>
      calls
        .slice(beforeRetry)
        .filter(
          (call) =>
            typeof call === "object" &&
            call !== null &&
            "WebCloudStatus" in call,
        ).length > 0,
  );
});

test("narrow windows keep the console screens usable", async () => {
  const { modules } = fixture();
  const app = await open("../../App.tsx", { width: 390, height: 844, modules });
  await app.waitFor("id:library-screen");
  await app.waitFor("text:All workspaces");
  await app.waitFor("text:Fix the overview");
  await app.press("id:library-session-codex/demo");
  await app.waitFor("id:session-screen");
  await app.waitFor("text:Conversation");
  await app.waitFor("text:First turn");
  await app.press("id:mobile-nav-cloud");
  await app.waitFor("text:Cloud library");
  await app.press("id:mobile-nav-shares");
  await app.waitFor("text:cap-web-abc");
  await app.press("id:mobile-nav-settings");
  await app.waitFor("text:Configuration loaded");
  expect(app.texts()).toContain("Local archive");
});

test("settings saves config, stores credentials and restores an offloaded session", async () => {
  const { calls, state, modules } = fixture();
  const app = await open("../../App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:library-screen");
  await app.press("id:nav-settings");
  await app.waitFor("text:Configuration loaded");
  expect(app.texts()).toContain("Object storage");
  expect(app.texts()).toContain("Local archive");
  expect(app.texts()).toContain("Retired session");

  await app.type("id:settings-editor", "code --wait");
  await app.waitFor("text:Unsaved changes");
  await app.press("id:settings-save");
  await app.waitFor("text:Settings saved");
  expect(state.configText).toContain('command = "code --wait"');

  await app.type("id:credential-access-key", "AKIATEST");
  await app.type("id:credential-secret-key", "SECRETTEST");
  await app.press("id:credentials-save");
  await app.waitFor("text:S3 credentials stored in the OS keychain");
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebCredentialsSet" in call &&
        (call as { WebCredentialsSet: { access_key_id: string } }).WebCredentialsSet
          .access_key_id === "AKIATEST",
    ),
  ).toBe(true);
  expect(app.value("id:credential-secret-key") ?? "").toBe("");

  await app.press("id:storage-vacuum");
  await app.waitFor("text:Vacuum archive database?");
  await app.press("text:Vacuum archive >> nth=0");
  await app.waitFor("text:Storage action complete");
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebStorageAction" in call &&
        (call as { WebStorageAction: { action: string } }).WebStorageAction.action ===
          "vacuum",
    ),
  ).toBe(true);

  await app.press("text:Restore");
  await app.waitFor("text:Restored from cloud");
  expect(
    calls.some(
      (call) =>
        typeof call === "object" &&
        call !== null &&
        "WebSessionRestore" in call,
    ),
  ).toBe(true);
});
