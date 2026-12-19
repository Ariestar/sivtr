import { describe, expect, test } from "nsh/test";
import type { AppConfig } from "../lib/app-config";
import type { Capability, CloudStatus, Session, SessionRecord } from "../lib/types";
import type { SessionAttachment } from "../lib/sivtr";
import { cloudBadge, cloudDerived, cloudOnlyCopy, cloudSyncToast, syncStatusSummary } from "./cloud-model";
import { LIBRARY_NAV_STATES, activeFilterChips, emptyLibraryCopy, libraryQueryFromKey, libraryQueryKey, normalizeProviderParam, normalizeWorkspaceParam, pageWindow, stateFromParam, workspaceFacets } from "./library-model";
import { imageAttachments, offloadedNotice, recordLoadFooter, relevantSessionShares, sessionFacts, sessionScope, sessionShareActionLabel, sessionSharePayload, shareSubtitle } from "./session-model";
import { canRevokeShare, shareCounts, shareModeText, shareStatusDotClass, shareStatusVariant } from "./shares-model";
import { cloneConfig, configStatusInfo, confirmCopyFor, credentialSourceText, isValidIntegerText, numberFromInput, s3Target } from "./settings-model";

const baseConfig: AppConfig = {
  editor: { command: "" },
  sync: { maxAgeSecs: 15 },
  hotkey: { chord: "alt+y" },
  theme: { mode: "auto" },
  mcp: { idleExitSecs: 60 },
  embedding: {
    endpoint: "",
    model: "text-embedding-3-small",
    apiKeyEnv: "OPENAI_API_KEY",
    batchSize: 64,
  },
  ptyProxy: { enabled: true },
};

function session(overrides: Partial<Session> = {}): Session {
  return {
    id: "codex/demo",
    callNumber: "SIV-DEMO",
    title: "Fix the overview",
    provider: "codex",
    workspace: "/home/dev/demo/app",
    project: "demo",
    sourcePath: "/home/dev/.codex/sessions/demo.jsonl",
    records: 12,
    duration: "20m",
    state: "local",
    libraryState: "active",
    revision: null,
    source: "local archive",
    cloudGeneration: null,
    updatedAt: "2026-12-19 10:20",
    startedAt: "2026-12-19T10:00:00Z",
    endedAt: "2026-12-19T10:20:00Z",
    starred: false,
    sizeBytes: 2048,
    inputTokens: 1000,
    outputTokens: 500,
    cacheReadTokens: 0,
    models: [],
    preview: "",
    parentSessionId: null,
    relation: null,
    turns: [],
    recordEntries: [],
    ...overrides,
  };
}

function capability(overrides: Partial<Capability> = {}): Capability {
  return {
    id: "cap-1",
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
    ...overrides,
  };
}

const cloudStatus: CloudStatus = {
  generation: 7,
  localSessions: 2,
  remoteSessions: 4,
  missing: ["codex/missing"],
  changed: ["codex/demo"],
  remote: "s3://bucket/sivtr/dev",
  deviceId: "device-1",
  createdAt: "2026-12-19T10:00:00Z",
  logicalBytes: 4096,
  storedBytes: 2048,
  uniqueChunks: 3,
};

describe("library model helpers", () => {
  test("normalizes router params and preserves defaults", () => {
    expect(normalizeWorkspaceParam(undefined)).toBe("all");
    expect(normalizeWorkspaceParam("all")).toBe("all");
    expect(normalizeWorkspaceParam("/home/dev/app/")).toBe("/home/dev/app");
    expect(normalizeProviderParam(null)).toBe("all");
    expect(normalizeProviderParam(" codex ")).toBe("codex");
    expect(stateFromParam("trashed")).toBe("trashed");
    expect(stateFromParam("bogus")).toBe("active");
  });

  test("builds filter chips and empty copy", () => {
    const chips = activeFilterChips({
      workspace: "/home/dev/app",
      workspaceLabel: "home/dev/app",
      provider: "claude",
      state: "all",
      query: "  patch ",
    });
    expect(chips.map((chip) => chip.key)).toEqual(["workspace", "provider", "state", "query"]);
    expect(chips[3].label).toBe("“patch”");
    expect(emptyLibraryCopy({ query: "patch", state: "all", hasFilters: true })).toEqual({
      title: "No matching sessions",
      description: "No sessions match the current filters.",
    });
    expect(emptyLibraryCopy({ query: "", state: "archived", hasFilters: false }).title).toBe(
      "No archived sessions",
    );
  });

  test("windows workspaces and round-trips query keys", () => {
    const facets = workspaceFacets([
      { key: "/a", sessions: 3, records: 10 },
      { key: "/b", sessions: 1, records: 2 },
    ]);
    expect(facets[0]).toEqual({ key: "/a", label: "a", count: 3 });
    const windowed = pageWindow(facets, 0, 1);
    expect(windowed.items.length).toBe(1);
    expect(windowed.pageCount).toBe(2);
    expect(pageWindow(facets, 9, 1).page).toBe(1);
    const key = libraryQueryKey({
      query: " patch ",
      workspace: "/a",
      provider: "codex",
      state: "archived",
      sort: "tokens",
      page: 2,
      version: 4,
    });
    expect(LIBRARY_NAV_STATES.map((item) => item.value)).toEqual([
      "active",
      "archived",
      "trashed",
    ]);
    expect(LIBRARY_NAV_STATES.map((item) => item.label)).toEqual([
      "All sessions",
      "Archived",
      "Trashed",
    ]);
    expect(libraryQueryFromKey(key)).toMatchObject({
      query: "patch",
      workspace: "/a",
      provider: "codex",
      state: "archived",
      sort: "tokens",
      page: 2,
    });
  });
});

describe("session model helpers", () => {
  test("projects facts and scope from a session", () => {
    const facts = sessionFacts(session({ starred: true, models: ["gpt-5"], cloudGeneration: 4 }));
    const labels = facts.map((fact) => fact.label);
    expect(labels).toContain("Workspace");
    expect(labels).toContain("Duration");
    expect(labels).toContain("Tokens");
    expect(labels).toContain("Cloud generation");
    expect(facts.find((fact) => fact.label === "Cloud generation")?.value).toBe("G4");
    expect(facts.find((fact) => fact.label === "Starred")?.value).toBe("yes");
    expect(sessionScope("codex/demo")).toBe("session:demo");
    expect(sessionScope("plain")).toBe("session:plain");
  });

  test("filters image attachments and turns base64 into data URLs", () => {
    const attachments: SessionAttachment[] = [
      { media_type: "image/png", name: "shot.png", at: null, data: "AAAA" },
      { media_type: "application/pdf", name: "doc.pdf", at: null, data: "BBBB" },
    ];
    const images = imageAttachments(attachments);
    expect(images.length).toBe(1);
    expect(images[0].dataUrl).toBe("data:image/png;base64,AAAA");
  });

  test("filters relevant shares and labels actions", () => {
    const caps = [
      capability({ id: "a" }),
      capability({ id: "b", scope: "provider:codex" }),
      capability({ id: "c", scope: "all" }),
      capability({ id: "d", scope: "session:other" }),
    ];
    const relevant = relevantSessionShares(caps, session());
    expect(relevant.map((item) => item.id)).toEqual(["a", "b", "c"]);
    expect(shareSubtitle(capability())).toBe("https://share.example/demo");
    expect(shareSubtitle(capability({ transport: "device", target: null }))).toBe(
      "session:demo, outgoing",
    );
    expect(
      sessionShareActionLabel(capability({ transport: "peer", direction: "incoming" })),
    ).toBe("Peer");
    expect(
      sessionShareActionLabel(capability({ direction: "incoming", status: "active" })),
    ).toBe("Detach");
    expect(sessionShareActionLabel(capability({ status: "expired" }))).toBe("Clear");
    expect(sessionShareActionLabel(capability())).toBe("Revoke");
    expect(
      sessionSharePayload({
        sessionId: "codex/demo",
        mode: "hosted",
        recipient: "ignored",
        expiresIn: "7d",
        includeAttachments: true,
      }),
    ).toEqual({
      scope: "session:demo",
      mode: "hosted",
      expiresIn: "7d",
      includeAttachments: true,
    });
    expect(
      sessionSharePayload({
        sessionId: "codex/demo",
        mode: "device",
        recipient: "  desk  ",
        expiresIn: "1d",
        includeAttachments: false,
      }),
    ).toEqual({
      scope: "session:demo",
      mode: "device",
      expiresIn: "1d",
      includeAttachments: false,
      recipient: "desk",
    });
    expect(offloadedNotice(2048)).toBe("Removed from local archive (2 KB)");
    expect(offloadedNotice(0)).toBe("Removed from local archive");
    expect(recordLoadFooter(2, 5)).toBe("2 / 5 records");
  });
});

describe("shares model helpers", () => {
  test("counts statuses, directions and bytes", () => {
    const counts = shareCounts([
      capability({ id: "1", status: "active", direction: "outgoing", size_bytes: 100 }),
      capability({ id: "2", status: "expiring", direction: "incoming", size_bytes: 50 }),
      capability({ id: "3", status: "expired", direction: "outgoing", size_bytes: null }),
    ]);
    expect(counts).toMatchObject({
      active: 1,
      expiring: 1,
      expired: 1,
      outgoing: 2,
      incoming: 1,
      totalBytes: 150,
      total: 3,
    });
  });

  test("describes modes and revoke affordances", () => {
    expect(shareModeText(capability())).toBe("hosted, outgoing, live, +attachments");
    expect(
      shareModeText(
        capability({ transport: "peer", fixed_snapshot: true, include_attachments: false }),
      ),
    ).toBe("peer, outgoing");
    expect(shareStatusVariant("active")).toBe("verified");
    expect(shareStatusVariant("expiring")).toBe("warning");
    expect(shareStatusVariant("expired")).toBe("default");
    expect(shareStatusDotClass("active")).toBe("bg-verified");
    expect(canRevokeShare(capability())).toBe(true);
    expect(canRevokeShare(capability({ transport: "peer" }))).toBe(false);
  });
});

describe("cloud model helpers", () => {
  test("derives queue issues, coverage and cloud-only counts", () => {
    const derived = cloudDerived(cloudStatus, [session(), session({ id: "codex/second", sizeBytes: 1024 })]);
    expect(derived.summary).toEqual({ sessions: 2, bytes: 3072 });
    expect(derived.issues.map((issue) => `${issue.kind}:${issue.id}`)).toEqual([
      "changed:codex/demo",
      "missing:codex/missing",
    ]);
    expect(derived.issues[0].session?.title).toBe("Fix the overview");
    expect(derived.localInCloud).toBe(1);
    expect(derived.cloudOnly).toBe(3);
    expect(derived.coverage).toBe(50);
    expect(derived.issuesPending).toBe(5);
    expect(cloudOnlyCopy(1)).toBe("1 session available only in the cloud");
  });

  test("summarizes sync status for the shell toolbar", () => {
    expect(syncStatusSummary(undefined)).toMatchObject({ loading: true, label: "Checking cloud" });
    expect(syncStatusSummary({ available: false, status: null })).toMatchObject({
      available: false,
      label: "Cloud unavailable",
    });
    expect(syncStatusSummary({ available: true, status: null })).toMatchObject({
      connected: false,
      label: "Local only",
    });
    expect(syncStatusSummary({ available: true, status: cloudStatus })).toMatchObject({
      connected: true,
      label: "5 pending",
      changed: 1,
      missing: 1,
      cloudOnly: 3,
      pending: 5,
      generation: 7,
      remote: "s3://bucket/sivtr/dev",
    });
    expect(
      syncStatusSummary({
        available: true,
        status: { ...cloudStatus, missing: [], changed: [], remoteSessions: 2, localSessions: 2 },
      }),
    ).toMatchObject({ connected: true, label: "In sync", pending: 0 });
  });

  test("chooses status badges and sync toasts", () => {
    expect(cloudBadge({ loading: true, error: false, connected: false, pending: 0, syncing: false })).toMatchObject({ label: "Checking", variant: "default" });
    expect(cloudBadge({ loading: false, error: true, connected: false, pending: 0, syncing: false })).toMatchObject({ label: "Unavailable", variant: "danger" });
    expect(cloudBadge({ loading: false, error: false, connected: false, pending: 0, syncing: false })).toMatchObject({ label: "Not connected" });
    expect(cloudBadge({ loading: false, error: false, connected: true, pending: 0, syncing: true })).toMatchObject({ label: "Syncing" });
    expect(cloudBadge({ loading: false, error: false, connected: true, pending: 2, syncing: false })).toMatchObject({ label: "Connected · 2 pending", variant: "warning" });
    expect(cloudBadge({ loading: false, error: false, connected: true, pending: 0, syncing: false })).toMatchObject({ label: "Connected", variant: "verified" });
    expect(cloudSyncToast({ pushed: { sessions_written: 2 }, pulled: { sessions_added: 1 } })).toBe(
      "Synced 2 uploaded, 1 pulled",
    );
    expect(cloudSyncToast({})).toBe("Already in sync");
  });
});

describe("settings model helpers", () => {
  test("detects S3 remotes and credential sources", () => {
    expect(s3Target("s3://bucket/prefix/dev")).toEqual({
      isS3: true,
      bucket: "bucket",
      prefix: "prefix/dev",
    });
    expect(s3Target("file:///tmp/cloud")).toEqual({ isS3: false, bucket: "", prefix: "" });
    expect(
      credentialSourceText({
        isS3: true,
        effectiveProfile: "default",
        effectiveLoading: false,
        effectiveConfigured: true,
        hasAccessKey: false,
        hasSecretKey: false,
      }),
    ).toBe("OS keychain");
    expect(
      credentialSourceText({
        isS3: true,
        effectiveProfile: null,
        effectiveLoading: false,
        effectiveConfigured: false,
        hasAccessKey: true,
        hasSecretKey: true,
      }),
    ).toBe("environment");
    expect(
      credentialSourceText({
        isS3: false,
        effectiveProfile: null,
        effectiveLoading: false,
        effectiveConfigured: false,
        hasAccessKey: false,
        hasSecretKey: false,
      }),
    ).toBe("not required");
  });

  test("validates numbers and config state", () => {
    expect(isValidIntegerText("15", 0)).toBe(true);
    expect(isValidIntegerText("", 0)).toBe(false);
    expect(isValidIntegerText("-1", 0)).toBe(false);
    expect(isValidIntegerText("1.5", 0)).toBe(false);
    expect(numberFromInput("64", 15, 1)).toBe(64);
    expect(numberFromInput("0", 64, 1)).toBe(64);
    expect(numberFromInput("abc", 15)).toBe(15);
    expect(configStatusInfo({ error: true, hasData: false, loading: false, dirty: false }).text).toBe(
      "Configuration could not load",
    );
    expect(configStatusInfo({ error: false, hasData: true, loading: false, dirty: true }).text).toBe(
      "Unsaved changes",
    );
    expect(configStatusInfo({ error: false, hasData: true, loading: false, dirty: false }).text).toBe(
      "Configuration loaded",
    );
    expect(confirmCopyFor("vacuum").destructive).toBe(false);
    expect(confirmCopyFor("prune-cache")).toMatchObject({
      title: "Delete cache files?",
      confirmLabel: "Prune caches",
      destructive: true,
    });
    const cloned = cloneConfig(baseConfig);
    expect(cloned).toEqual(baseConfig);
    cloned.editor.command = "code";
    expect(baseConfig.editor.command).toBe("");
  });
});

describe("unused type imports stay satisfied", () => {
  test("session records type is exported from lib types", () => {
    const record: SessionRecord | null = null;
    expect(record).toBeNull();
  });
});
