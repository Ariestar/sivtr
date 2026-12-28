import { expect, test } from "nsh/test";
import { splitCommandLine } from "../console/thread-model";
import {
  continueRequestFields,
  draftPatchFromProfile,
  joinCommandLine,
  mcpRowsFromServers,
  normalizeExecutionProfileInput,
  parseExecutionProfiles,
  readMcpServers,
  removeExecutionProfile,
  roomDrafts,
  turnReferenceAddress,
  updateRoomDraft,
  upsertExecutionProfile,
  type ExecutionProfile,
} from "./thread-state";

test("turn references use thread/<id>@<version>/<turn> addresses", () => {
  expect(
    turnReferenceAddress({
      threadId: "thread-other",
      versionId: "v9",
      turnId: "turn-3",
    }),
  ).toBe("thread/thread-other@v9/turn-3");
  expect(
    turnReferenceAddress({ threadId: "thread-other", versionId: "", turnId: "turn-3" }),
  ).toBeNull();
  expect(
    turnReferenceAddress({ threadId: "thread-other", versionId: "v9", turnId: "a\nb" }),
  ).toBeNull();
});

test("MCP stdio rows convert to strict mcp_servers and round-trip argv", () => {
  const rows = [
    { name: "", command: "", args: "" },
    { name: " fs ", command: " npx ", args: '-y pkg "a b"' },
  ];
  const parsed = readMcpServers(rows);
  expect(parsed.error).toBe("");
  expect(parsed.servers).toEqual([
    { name: "fs", command: "npx", args: ["-y", "pkg", "a b"] },
  ]);
  expect(parsed.servers.length).toBe(1);
  expect(mcpRowsFromServers(parsed.servers)).toEqual([
    { name: "fs", command: "npx", args: '-y pkg "a b"' },
  ]);
  expect(readMcpServers(mcpRowsFromServers(parsed.servers))).toEqual(parsed);

  expect(readMcpServers([{ name: "fs", command: "", args: "" }]).error).toContain(
    "needs a name and command",
  );
  expect(readMcpServers([{ name: "fs", command: "npx", args: "--x" }]).error).toBe("");
  expect(
    readMcpServers([
      { name: "fs", command: "npx", args: "" },
      { name: "fs", command: "node", args: "" },
    ]).error,
  ).toContain("Duplicate MCP server");
});

test("command line quoting restores arguments with spaces, quotes and backslashes", () => {
  const argv = ["npx", "-y", "a b", 'say "hi"', "c\\d"];
  const line = joinCommandLine(argv);
  expect(line).toBe('npx -y "a b" "say \\"hi\\"" "c\\\\d"');
  expect(splitCommandLine(line)).toEqual(argv);

  const windows = ["git", "-C", "C:\\repo", "status"];
  expect(splitCommandLine(joinCommandLine(windows))).toEqual(windows);
  expect(splitCommandLine('git -C "C:\\repo" status')).toEqual(windows);
  expect(splitCommandLine('--label "" tail')).toEqual(["--label", "", "tail"]);
});

test("MCP arguments preserve quoted empties and whitespace across profiles and drafts", () => {
  const parsed = readMcpServers([
    {
      name: " fs ",
      command: " npx ",
      args: '--label "" tail " padded " "   "',
    },
  ]);
  expect(parsed.error).toBe("");
  expect(parsed.servers).toEqual([
    {
      name: "fs",
      command: "npx",
      args: ["--label", "", "tail", " padded ", "   "],
    },
  ]);
  expect(readMcpServers(mcpRowsFromServers(parsed.servers))).toEqual(parsed);
  expect(readMcpServers([{ name: "fs", command: "npx", args: "   " }]).servers).toEqual([
    { name: "fs", command: "npx", args: [] },
  ]);

  const normalized = normalizeExecutionProfileInput({
    name: " Padded ",
    provider: " codex ",
    argv: ["codex-acp", " padded argv ", "", "C:\\repo"],
    mcpServers: [
      { name: " fs ", command: " npx ", args: [" padded ", "   ", "", "--label"] },
    ],
  });
  if (!normalized.ok) throw new Error(normalized.error);
  expect(normalized.value).toEqual({
    name: "Padded",
    provider: "codex",
    argv: ["codex-acp", " padded argv ", "", "C:\\repo"],
    mcpServers: [
      { name: "fs", command: "npx", args: [" padded ", "   ", "", "--label"] },
    ],
  });

  const saved = parseExecutionProfiles(
    JSON.stringify([{ id: "profile-args", ...normalized.value }]),
  );
  expect(saved).toEqual([{ id: "profile-args", ...normalized.value }]);

  const patch = draftPatchFromProfile(saved[0] as ExecutionProfile);
  expect(patch.command).toBe('codex-acp " padded argv " "" "C:\\\\repo"');
  expect(splitCommandLine(patch.command ?? "")).toEqual(normalized.value.argv);
  expect(readMcpServers(patch.mcpServers ?? [])).toEqual({
    servers: normalized.value.mcpServers,
    error: "",
  });
});

test("mode switches clear draft consent at the shared draft boundary", () => {
  roomDrafts.set({});
  updateRoomDraft("thread-a", { mode: "terminal", consent: true, terminalCommand: "echo hi" });
  expect(roomDrafts()["thread-a"]?.consent).toBe(false);
  updateRoomDraft("thread-a", { consent: true });
  expect(roomDrafts()["thread-a"]?.consent).toBe(true);

  updateRoomDraft("thread-a", { prompt: "keep editing" });
  expect(roomDrafts()["thread-a"]?.consent).toBe(true);

  updateRoomDraft("thread-a", { mode: "agent", consent: true });
  expect(roomDrafts()["thread-a"]?.mode).toBe("agent");
  expect(roomDrafts()["thread-a"]?.consent).toBe(false);

  updateRoomDraft("thread-a", { consent: true });
  updateRoomDraft("thread-a", { mode: "agent" });
  expect(roomDrafts()["thread-a"]?.consent).toBe(true);

  updateRoomDraft("thread-a", { mode: "terminal" });
  expect(roomDrafts()["thread-a"]?.consent).toBe(false);
  roomDrafts.set({});
});

test("continue request fields use references instead of turns for cross-Thread selections", () => {
  const digest = "a".repeat(64);
  const fields = continueRequestFields({
    threadId: "thread-live",
    version: "v2",
    node: "local",
    cwd: "/repo",
    command: ["codex-acp", "--stdio"],
    provider: "codex",
    participant: "main",
    fresh: false,
    seeds: ["turn-1"],
    references: ["thread/thread-other@v9/turn-3"],
    referenceDigest: digest,
    mcpServers: [{ name: "fs", command: "npx", args: ["-y", "pkg"] }],
  });
  expect(fields).toEqual({
    thread: "thread-live",
    version: "v2",
    node: "local",
    cwd: "/repo",
    command: ["codex-acp", "--stdio"],
    consent: true,
    participant: "main",
    fresh: true,
    provider: "codex",
    mcp_servers: [{ name: "fs", command: "npx", args: ["-y", "pkg"] }],
    references: ["thread/thread-other@v9/turn-3"],
    reference_digest: digest,
  });
  expect("turns" in fields).toBe(false);
});

test("same-Thread selections keep the legacy turns field and no selection sends neither", () => {
  const legacy = continueRequestFields({
    threadId: "thread-live",
    node: "local",
    cwd: "/repo",
    command: ["codex-acp", "--stdio"],
    participant: "main",
    fresh: false,
    seeds: ["turn-2"],
  });
  expect(legacy).toEqual({
    thread: "thread-live",
    node: "local",
    cwd: "/repo",
    command: ["codex-acp", "--stdio"],
    consent: true,
    participant: "main",
    fresh: true,
    turns: ["turn-2"],
  });
  expect("references" in legacy).toBe(false);
  expect("mcp_servers" in legacy).toBe(false);

  const plain = continueRequestFields({
    threadId: "thread-live",
    node: "local",
    cwd: "/repo",
    command: ["codex-acp"],
    participant: "main",
    fresh: false,
    references: [],
  });
  expect(plain.fresh).toBe(false);
  expect("turns" in plain).toBe(false);
  expect("references" in plain).toBe(false);
  expect("reference_digest" in plain).toBe(false);
});

test("execution profiles validate argv/MCP, upsert by name and never carry consent", () => {
  expect(
    normalizeExecutionProfileInput({
      name: " ",
      provider: "codex",
      argv: ["codex-acp"],
      mcpServers: [],
    }).ok,
  ).toBe(false);
  expect(
    normalizeExecutionProfileInput({
      name: "Codex",
      provider: "codex",
      argv: [],
      mcpServers: [],
    }).ok,
  ).toBe(false);
  expect(
    normalizeExecutionProfileInput({
      name: "Codex",
      provider: "codex",
      argv: ["codex-acp"],
      mcpServers: [{ name: "bad", command: "", args: [] }],
    }).ok,
  ).toBe(false);

  const first = upsertExecutionProfile(
    [],
    {
      name: "Codex",
      provider: "codex",
      argv: ["codex-acp", "--stdio"],
      mcpServers: [{ name: "fs", command: "npx", args: ["-y", "pkg"] }],
    },
    "profile-1",
  );
  if (!first.ok) throw new Error(first.error);
  expect(first.profile).toEqual({
    id: "profile-1",
    name: "Codex",
    provider: "codex",
    argv: ["codex-acp", "--stdio"],
    mcpServers: [{ name: "fs", command: "npx", args: ["-y", "pkg"] }],
  });

  const updated = upsertExecutionProfile(
    first.profiles,
    {
      name: "codex",
      provider: "claude",
      argv: ["claude-agent-acp"],
      mcpServers: [],
    },
    "profile-2",
  );
  if (!updated.ok) throw new Error(updated.error);
  expect(updated.profiles).toHaveLength(1);
  expect(updated.profile.id).toBe("profile-1");
  expect(updated.profiles[0]?.provider).toBe("claude");

  const added = upsertExecutionProfile(
    updated.profiles,
    { name: "Other", provider: "", argv: ["other-acp"], mcpServers: [] },
    "profile-3",
  );
  if (!added.ok) throw new Error(added.error);
  expect(added.profiles.map((profile) => profile.id)).toEqual(["profile-1", "profile-3"]);
  expect(removeExecutionProfile(added.profiles, "profile-1").map((p) => p.id)).toEqual([
    "profile-3",
  ]);
});

test("saved profile parsing drops unknown fields such as consent and invalid entries", () => {
  const stored = JSON.stringify([
    {
      id: "p1",
      name: "Codex",
      provider: "codex",
      argv: ["codex-acp", "--stdio"],
      mcpServers: [{ name: "fs", command: "npx", args: ["-y", "pkg"] }],
      consent: true,
      token: "should-not-be-kept",
    },
    { id: "bad", name: "", provider: "", argv: ["x"], mcpServers: [] },
    { id: "bad2", name: "No argv", provider: "", argv: [], mcpServers: [] },
  ]);
  const parsed = parseExecutionProfiles(stored);
  expect(parsed).toEqual([
    {
      id: "p1",
      name: "Codex",
      provider: "codex",
      argv: ["codex-acp", "--stdio"],
      mcpServers: [{ name: "fs", command: "npx", args: ["-y", "pkg"] }],
    },
  ]);
  expect(parseExecutionProfiles(null)).toEqual([]);
  expect(parseExecutionProfiles("[]")).toEqual([]);

  const profile: ExecutionProfile = parsed[0];
  const patch = draftPatchFromProfile(profile);
  expect("consent" in patch).toBe(false);
  expect(patch).toEqual({
    provider: "codex",
    command: "codex-acp --stdio",
    mcpServers: [{ name: "fs", command: "npx", args: "-y pkg" }],
  });
});
