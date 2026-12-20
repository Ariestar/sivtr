import { expect, open, test } from "nsh/test";

type JsonObject = Record<string, unknown>;

type FixtureTurn = {
  turn_id: string;
  content_hash: string;
  provenance: Record<string, unknown>;
  derived_from?: string;
  body: { cell: string; kind: string; source: string; source_revision: string; index: number }[];
  created_at: string;
  items: { cell: string; kind: string; source: string; source_revision: string; index: number; value: unknown }[];
};

type FixtureVersion = {
  id: string;
  parents: string[];
  turns: string[];
  created_by: string;
  created_at: string;
  message?: string;
  relation: string;
  labels: string[];
  annotations: { position: number; kind: string; label?: string }[];
};

type FixtureThread = {
  id: string;
  space_id: string;
  head_version: string;
  title: string;
  labels: string[];
  tags: string[];
  project: string;
  workspace_key?: string;
  forked_from?: { thread_id: string; version_id: string } | null;
  pinned?: boolean;
  archived: boolean;
  deleted: boolean;
  policy: string;
  sync_state: string;
  created_by: string;
  created_at: string;
  updated_at: string;
  turns: FixtureTurn[];
  versions: FixtureVersion[];
};

type FixtureRun = {
  id: string;
  thread_id: string;
  base_version: string;
  last_version: string;
  provider: string;
  profile_fingerprint: string;
  node_id: string;
  cwd: string;
  session_id: string | null;
  status: "running" | "idle" | "failed" | "cancelled";
  lease_until?: string | null;
  error?: string | null;
  created_at: string;
  updated_at: string;
};

const HASH = (n: number) => `${n.toString(16)}${"0".repeat(63)}`.slice(0, 64);

function makeTurn(n: number, text: string): FixtureTurn {
  return {
    turn_id: `turn-${n}`,
    content_hash: `hash-${n}`,
    provenance: {
      source_kind: "agent",
      provider: "codex",
      source_id: `native-${n}`,
      capture_source: `legacy-${n}`,
      event_start: n,
      event_end: n,
      started_at: "2026-12-19T10:00:00Z",
      ended_at: "2026-12-19T10:05:00Z",
      model: "gpt-5",
      original_ref: `session/legacy-${n}/${n}`,
    },
    body: [{ cell: `cell-${n}`, kind: "record", source: `legacy-${n}`, source_revision: "rev", index: 1 }],
    created_at: "2026-12-19T10:00:00Z",
    items: [
      {
        cell: `cell-${n}`,
        kind: "record",
        source: `legacy-${n}`,
        source_revision: "rev",
        index: 1,
        value: {
          parts: [
            { seq: 1, kind: "message", role: "user", content: { Text: { content: text } } },
            { seq: 2, kind: "message", role: "assistant", content: { Text: { content: `handled: ${text}` } } },
          ],
        },
      },
    ],
  };
}

function makeAttachmentTurn(): FixtureTurn {
  return {
    turn_id: "turn-file",
    content_hash: "hash-file",
    provenance: {
      source_kind: "terminal",
      provider: "terminal",
      source_id: "terminal-1",
      capture_source: "legacy-file",
      started_at: "2026-12-19T10:06:00Z",
      ended_at: "2026-12-19T10:07:00Z",
    },
    body: [{ cell: "cell-file", kind: "event", source: "legacy-file", source_revision: "rev", index: 1 }],
    created_at: "2026-12-19T10:06:00Z",
    items: [
      {
        cell: "cell-file",
        kind: "event",
        source: "legacy-file",
        source_revision: "rev",
        index: 1,
        value: { kind: "message", role: "assistant", text: "attached the report" },
      },
      {
        cell: "cell-file-2",
        kind: "event",
        source: "legacy-file",
        source_revision: "rev",
        index: 2,
        value: {
          kind: "attachment",
          media_type: "image/png",
          name: "diagram.png",
          hash: "abcdef0123456789",
          bytes: 2048,
        },
      },
    ],
  };
}

function baseFixture(options: {
  extraThreads?: number;
  manyTurns?: boolean;
  importedThreads?: number;
  multiWorkspace?: boolean;
} = {}) {
  const spaces = [
    {
      id: "personal",
      name: "Personal",
      kind: "personal",
      policy: "cloud-backed",
      created_at: "2026-12-19T09:00:00Z",
      thread_count: 2 + (options.extraThreads ?? 0) + (options.importedThreads ?? 0),
    },
    {
      id: "team:core",
      name: "Core Team",
      kind: "team",
      policy: "cloud-backed",
      team_group: "core",
      created_at: "2026-12-19T09:00:00Z",
      thread_count: 0,
    },
  ];
  const turns = options.manyTurns
    ? Array.from({ length: 25 }, (_, index) => makeTurn(index + 1, `work item ${index + 1}`))
    : [makeTurn(1, "Inspect the patch"), makeTurn(2, "Run the tests")];
  const versions: FixtureVersion[] = [
    {
      id: HASH(1),
      parents: [],
      turns: turns.map((turn) => turn.turn_id),
      created_by: "local",
      created_at: "2026-12-19T10:00:00Z",
      relation: "initial",
      labels: ["release"],
      annotations: [],
    },
    {
      id: HASH(2),
      parents: [HASH(1)],
      turns: [turns[0].turn_id],
      created_by: "local",
      created_at: "2026-12-19T11:00:00Z",
      message: "cherry-pick one turn",
      relation: "merge",
      labels: ["checkpoint"],
      annotations: [{ position: 1, kind: "bookmark", label: "note" }],
    },
  ];
  const threads: FixtureThread[] = [
    {
      id: "thread-live",
      space_id: "personal",
      head_version: HASH(1),
      title: "Fix the overview",
      labels: ["release"],
      tags: ["repo"],
      project: "demo",
      workspace_key: "demo",
      forked_from: null,
      pinned: true,
      archived: false,
      deleted: false,
      policy: "inherit",
      sync_state: "synced",
      created_by: "local",
      created_at: "2026-12-19T10:00:00Z",
      updated_at: "2026-12-19T10:00:00Z",
      turns,
      versions,
    },
    {
      id: "thread-fork",
      space_id: "personal",
      head_version: HASH(3),
      title: "Review the patch",
      labels: [],
      tags: [],
      project: options.multiWorkspace ? "other" : "demo",
      workspace_key: options.multiWorkspace ? "other" : "demo",
      forked_from: { thread_id: "thread-live", version_id: HASH(1) },
      archived: false,
      deleted: false,
      policy: "inherit",
      sync_state: "pending",
      created_by: "local",
      created_at: "2026-12-19T11:00:00Z",
      updated_at: "2026-12-19T11:00:00Z",
      turns: [...turns, makeAttachmentTurn()],
      versions: [
        versions[1],
        {
          id: HASH(3),
          parents: [HASH(1), HASH(2)],
          turns: [turns[0].turn_id, "turn-file"],
          created_by: "external",
          created_at: "2026-12-19T11:30:00Z",
          message: "fork head",
          relation: "compose",
          labels: [],
          annotations: [],
        },
      ],
    },
  ];
  for (let index = 0; index < (options.extraThreads ?? 0); index += 1) {
    const id = `thread-extra-${index + 1}`;
    const turn = makeTurn(100 + index, `extra thread ${index + 1}`);
    threads.push({
      id,
      space_id: "personal",
      head_version: HASH(100 + index),
      title: `Extra Thread ${index + 1}`,
      labels: [],
      tags: [],
      project: "demo",
      workspace_key: "demo",
      forked_from: null,
      archived: false,
      deleted: false,
      policy: "inherit",
      sync_state: "pending",
      created_by: "local",
      created_at: "2026-12-19T09:00:00Z",
      updated_at: "2026-12-19T09:00:00Z",
      turns: [turn],
      versions: [
        {
          id: HASH(100 + index),
          parents: [],
          turns: [turn.turn_id],
          created_by: "local",
          created_at: "2026-12-19T09:00:00Z",
          relation: "initial",
          labels: [],
          annotations: [],
        },
      ],
    });
  }
  for (let index = 0; index < (options.importedThreads ?? 0); index += 1) {
    const id = `thread-imported-${index + 1}`;
    const turn = makeTurn(200 + index, `imported session ${index + 1}`);
    threads.push({
      id,
      space_id: "personal",
      head_version: HASH(200 + index),
      title: `Imported session ${index + 1}`,
      labels: [],
      tags: [],
      project: "demo",
      workspace_key: "demo",
      forked_from: null,
      archived: false,
      deleted: false,
      policy: "inherit",
      sync_state: "pending",
      created_by: "migration",
      created_at: "2026-12-19T08:00:00Z",
      updated_at: "2026-12-19T08:00:00Z",
      turns: [turn],
      versions: [
        {
          id: HASH(200 + index),
          parents: [],
          turns: [turn.turn_id],
          created_by: "migration",
          created_at: "2026-12-19T08:00:00Z",
          relation: "import",
          labels: [],
          annotations: [],
        },
      ],
    });
  }
  return { spaces, threads };
}

function fixture(options: {
  extraThreads?: number;
  manyTurns?: boolean;
  cloudConfigured?: boolean;
  importedThreads?: number;
  multiWorkspace?: boolean;
  richText?: boolean;
} = {}) {
  const state = baseFixture(options);
  if (options.richText) {
    const turn = state.threads[0]?.turns[1];
    const value = turn?.items[0]?.value as
      | { parts?: { role: string; content: { Text: { content: string } } }[] }
      | undefined;
    if (value?.parts && value.parts[1]) {
      value.parts[1].content.Text.content =
        "## Summary\n\n- **bold** item with `code`\n\n$$E = mc^2$$";
    }
  }
  const calls: JsonObject[] = [];
  const cloudCalls: JsonObject[] = [];
  let forkSequence = 1;
  let runSequence = 2;
  const runs: FixtureRun[] = [
    {
      id: "run-1",
      thread_id: "thread-live",
      base_version: HASH(1),
      last_version: HASH(1),
      provider: "codex",
      profile_fingerprint: "fixture-profile",
      node_id: "local",
      cwd: "/home/dev/demo/app",
      session_id: "acp-sess-1",
      status: "idle",
      lease_until: "2027-01-01T00:00:00Z",
      error: null,
      created_at: "2026-12-19T10:00:00Z",
      updated_at: "2026-12-19T10:00:00Z",
    },
  ];

  function findThread(id: string): FixtureThread | undefined {
    return state.threads.find((thread) => thread.id === id);
  }

  function versionFor(thread: FixtureThread, versionId: string | undefined): FixtureVersion {
    const found = thread.versions.find((version) => version.id === versionId);
    if (found) return found;
    const head = thread.versions.find((version) => version.id === thread.head_version);
    return head ?? thread.versions[0];
  }

  function runsFor(threadId: string): FixtureRun[] {
    return runs.filter((run) => run.thread_id === threadId);
  }

  function activeRunFor(threadId: string): FixtureRun | null {
    const threadRuns = runsFor(threadId);
    return (
      threadRuns.find((run) => run.status === "running") ??
      threadRuns[0] ??
      null
    );
  }

  function isActive(thread: FixtureThread): boolean {
    return Boolean(thread.pinned) || runs.some((run) => run.thread_id === thread.id && run.status === "running");
  }

  let streamRunId: string | null = null;
  let streamMode = "resume";

  function planForContinue(thread: FixtureThread, payload: JsonObject): JsonObject {
    const targetId =
      typeof payload.version === "string" ? payload.version : thread.head_version;
    const target = versionFor(thread, targetId);
    const provider = String(payload.provider ?? "codex");
    const run = activeRunFor(thread.id);
    let mode = "replay";
    let deltaTurnIds: string[] = [];
    let runId: string | null = null;
    let sessionId: string | null = null;
    if (run && run.session_id && (run.status === "idle" || run.status === "running")) {
      const last = versionFor(thread, run.last_version);
      const prefix =
        target.turns.length >= last.turns.length &&
        last.turns.every((turnId, index) => target.turns[index] === turnId);
      if (prefix) {
        deltaTurnIds = target.turns.slice(last.turns.length);
        mode = deltaTurnIds.length === 0 ? "resume" : "resume_with_delta";
        runId = run.id;
        sessionId = run.session_id;
      }
    }
    return {
      mode,
      reason: mode === "replay" ? "no_compatible_run" : "",
      thread_id: thread.id,
      target_version: target.id,
      provider,
      run_id: runId,
      profile_fingerprint: "fixture-profile",
      session_id: sessionId,
      cwd: String(payload.cwd),
      seed_turn_ids: mode === "replay" ? target.turns : [],
      seed_text: mode === "replay" ? "fixture seed" : "",
      delta_turn_ids: deltaTurnIds,
      delta_text: deltaTurnIds.length > 0 ? "fixture delta" : "",
    };
  }

  function summary(thread: FixtureThread): JsonObject {
    return {
      ...thread,
      pinned: Boolean(thread.pinned),
      turn_count: versionFor(thread, thread.head_version).turns.length,
      version_count: thread.versions.length,
      active_run: runs.find((run) => run.thread_id === thread.id && run.status === "running") ?? null,
    };
  }

  function show(thread: FixtureThread, payload: JsonObject): JsonObject {
    const version = versionFor(thread, typeof payload.version === "string" ? payload.version : undefined);
    const all = thread.turns.filter((turn) => version.turns.includes(turn.turn_id));
    const offset = Number(payload.turn_offset ?? payload.offset ?? 0);
    const limit = Number(payload.turn_limit ?? payload.limit ?? 20);
    const page = all.slice(offset, limit === 0 ? undefined : offset + limit);
    return {
      thread,
      version,
      is_head: version.id === thread.head_version,
      total_turns: all.length,
      turn_offset: offset,
      turn_limit: limit,
      turns: page.map((turn, index) => ({
        ...turn,
        number: offset + index + 1,
        position: offset + index + 1,
      })),
      fork_origin: thread.forked_from ?? null,
      active_run: activeRunFor(thread.id),
      runs: runsFor(thread.id),
    };
  }

  function handleThread(payload: JsonObject): JsonObject {
    calls.push(payload);
    const op = payload.op;
    if (op === "space_list") {
      return {
        spaces: state.spaces.map((space) => ({
          ...space,
          thread_count: state.threads.filter((thread) => thread.space_id === space.id && !thread.deleted).length,
        })),
      };
    }
    if (op === "space_set_policy") {
      const space = state.spaces.find((entry) => entry.id === payload.space);
      if (space) space.policy = String(payload.policy);
      return { space };
    }
    if (op === "thread_list") {
      const spaceId = typeof payload.space === "string" ? payload.space : "personal";
      const query = typeof payload.query === "string" ? payload.query.toLowerCase() : "";
      const base = state.threads.filter(
        (thread) =>
          thread.space_id === spaceId &&
          (!query || `${thread.title} ${thread.project} ${thread.labels.join(" ")}`.toLowerCase().includes(query)),
      );
      const facetMap = new Map<string, { key: string; label: string; count: number }>();
      for (const thread of base) {
        const key = thread.workspace_key ?? "";
        const label = thread.project?.trim() || key.trim() || "No workspace";
        const facet = facetMap.get(key);
        if (facet) facet.count += 1;
        else facetMap.set(key, { key, label, count: 1 });
      }
      const active = typeof payload.active === "boolean" ? payload.active : undefined;
      const workspaces = Array.isArray(payload.workspaces)
        ? (payload.workspaces as string[])
        : undefined;
      const filtered = base.filter((thread) => {
        if (active === true && !isActive(thread)) return false;
        if (active === false && isActive(thread)) return false;
        if (workspaces && !workspaces.includes(thread.workspace_key ?? "")) return false;
        return true;
      });
      const offset = Number(payload.offset ?? 0);
      const limit = Number(payload.limit ?? 25);
      return {
        total: filtered.length,
        offset,
        limit,
        threads: filtered.slice(offset, offset + limit).map(summary),
        workspaces: [...facetMap.values()].sort((left, right) =>
          left.label.localeCompare(right.label),
        ),
      };
    }
    if (op === "thread_show") {
      const id = typeof payload.thread === "string"
        ? payload.thread
        : typeof payload.ref === "string"
          ? payload.ref.replace(/^.*thread\//, "").split(/[@/]/)[0]
          : "";
      const thread = findThread(id);
      if (!thread) throw new Error("not_found: unknown thread");
      return show(thread, payload);
    }
    if (op === "thread_versions") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      return {
        thread,
        head: thread.head_version,
        versions: [...thread.versions].reverse().map((version) => ({
          ...version,
          is_head: version.id === thread.head_version,
          turn_count: version.turns.length,
        })),
      };
    }
    if (op === "thread_fork") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const forkId = `fork-${forkSequence++}`;
      const versionId = typeof payload.version === "string" ? payload.version : thread.head_version;
      const fork: FixtureThread = {
        ...thread,
        id: forkId,
        title: typeof payload.title === "string" && payload.title.trim()
          ? payload.title
          : `${thread.title} (fork)`,
        head_version: versionId,
        forked_from: { thread_id: thread.id, version_id: versionId },
          created_at: "2026-12-19T12:00:00Z",
        updated_at: "2026-12-19T12:00:00Z",
      };
      state.threads.push(fork);
      return { thread: fork, version: versionFor(fork, fork.head_version), zero_copy: true };
    }
    if (op === "thread_create" || op === "thread_new") {
      const id = `thread-new-${state.threads.length + 1}`;
      const turn = makeTurn(500 + state.threads.length, String(payload.text ?? "new work"));
      const version: FixtureVersion = {
        id: HASH(500 + state.threads.length),
        parents: [],
        turns: [turn.turn_id],
        created_by: "local",
        created_at: "2026-12-19T12:00:00Z",
        relation: "initial",
        labels: [],
        annotations: [],
      };
      const thread: FixtureThread = {
        id,
        space_id: String(payload.space ?? "personal"),
        head_version: version.id,
        title: String(payload.title ?? "Untitled Thread"),
        labels: [],
        tags: [],
        project: "demo",
        forked_from: null,
          archived: false,
        deleted: false,
        policy: "inherit",
        sync_state: "pending",
        created_by: "local",
        created_at: "2026-12-19T12:00:00Z",
        updated_at: "2026-12-19T12:00:00Z",
        turns: [turn],
        versions: [version],
      };
      state.threads.unshift(thread);
      return { thread, version, created: true };
    }
    if (op === "thread_merge" || op === "thread_cherry_pick") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const id = HASH(900 + thread.versions.length);
      const version: FixtureVersion = {
        id,
        parents: [thread.head_version, HASH(2)],
        turns: [thread.turns[0].turn_id, thread.turns[1]?.turn_id ?? "turn-2"],
        created_by: "local",
        created_at: "2026-12-19T12:30:00Z",
        message: "merged",
        relation: "merge",
        labels: [],
        annotations: [],
      };
      thread.versions.push(version);
      thread.head_version = id;
      return { thread, version, sources: payload.sources };
    }
    if (op === "thread_compose") {
      const sources = Array.isArray(payload.sources) ? payload.sources : [];
      const selectedTurns: FixtureTurn[] = [];
      const parents: string[] = [];
      for (const rawSource of sources) {
        const source = rawSource as JsonObject;
        const sourceThread = findThread(String(source.thread ?? source.from ?? ""));
        if (!sourceThread) throw new Error("not_found: unknown compose source");
        const version = versionFor(
          sourceThread,
          typeof source.version === "string" ? source.version : undefined,
        );
        parents.push(version.id);
        const turnIds = Array.isArray(source.turns)
          ? source.turns.map(String)
          : version.turns;
        for (const turnId of turnIds) {
          if (selectedTurns.some((turn) => turn.turn_id === turnId)) continue;
          const turn = sourceThread.turns.find((candidate) => candidate.turn_id === turnId);
          if (turn) selectedTurns.push(turn);
        }
      }
      const base = state.threads[0];
      const id = "composed-1";
      const version: FixtureVersion = {
        id: HASH(950),
        parents,
        turns: selectedTurns.map((turn) => turn.turn_id),
        created_by: "local",
        created_at: "2026-12-19T12:30:00Z",
        relation: "compose",
        labels: [],
        annotations: [],
      };
      const thread: FixtureThread = {
        ...base,
        id,
        title: String(payload.title ?? "Composed Thread"),
        head_version: version.id,
        forked_from: null,
          created_by: "local",
        turns: selectedTurns,
        versions: [version],
      };
      state.threads.unshift(thread);
      return { thread, version };
    }
    if (op === "thread_split") {
      const base = findThread(String(payload.thread));
      if (!base) throw new Error("not_found: unknown thread");
      const id = "split-1";
      const version: FixtureVersion = {
        id: HASH(960),
        parents: [base.head_version],
        turns: Array.isArray(payload.turns) ? payload.turns.map(String) : [base.turns[0].turn_id],
        created_by: "local",
        created_at: "2026-12-19T12:30:00Z",
        relation: "split",
        labels: [],
        annotations: [],
      };
      const thread: FixtureThread = {
        ...base,
        id,
        title: String(payload.title ?? `${base.title} (split)`),
        head_version: version.id,
          versions: [version],
      };
      state.threads.unshift(thread);
      return { thread, version };
    }
    if (op === "thread_edit" || op === "thread_mask" || op === "thread_replace") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const id = HASH(970 + thread.versions.length);
      const version: FixtureVersion = {
        id,
        parents: [thread.head_version],
        turns: [...versionFor(thread, thread.head_version).turns],
        created_by: "local",
        created_at: "2026-12-19T12:30:00Z",
        message: "edit",
        relation: "edit",
        labels: [],
        annotations: [],
      };
      thread.versions.push(version);
      thread.head_version = id;
      return { thread, version, derived_turn_id: "derived-turn", original_turn_id: "turn-1" };
    }
    if (op === "thread_exclude" || op === "thread_reorder" || op === "thread_undo" || op === "thread_restore") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const id = HASH(980 + thread.versions.length);
      const base = versionFor(thread, thread.head_version);
      const version: FixtureVersion = {
        id,
        parents: [base.id],
        turns: [...base.turns],
        created_by: "local",
        created_at: "2026-12-19T12:30:00Z",
        relation: op === "thread_restore" || op === "thread_undo" ? "restore" : String(op).replace("thread_", ""),
        labels: [],
        annotations: [],
      };
      thread.versions.push(version);
      thread.head_version = id;
      return { thread, version };
    }
    if (op === "thread_archive") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      thread.archived = payload.archived !== false;
      return { thread, archived: thread.archived };
    }
    if (op === "thread_update") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      if (typeof payload.pinned === "boolean") thread.pinned = payload.pinned;
      if (typeof payload.title === "string") thread.title = payload.title;
      return { thread };
    }
    if (op === "thread_delete") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      thread.deleted = payload.deleted !== false;
      return { thread, deleted: thread.deleted };
    }
    if (op === "thread_label") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const version = versionFor(thread, typeof payload.version === "string" ? payload.version : undefined);
      return { version: { ...version, labels: [...version.labels, String(payload.label)] } };
    }
    if (op === "thread_continue_stream_start") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const plan = planForContinue(thread, payload);
      let run = plan.run_id ? runs.find((candidate) => candidate.id === plan.run_id) : undefined;
      if (!run) {
        run = {
          id: `run-${runSequence++}`,
          thread_id: thread.id,
          base_version: String(plan.target_version),
          last_version: String(plan.target_version),
          provider: String(plan.provider),
          profile_fingerprint: "fixture-profile",
          node_id: "local",
          cwd: String(plan.cwd),
          session_id: "acp-stream",
          status: "running",
          lease_until: null,
          error: null,
          created_at: "2026-12-19T13:00:00Z",
          updated_at: "2026-12-19T13:00:00Z",
        };
        runs.unshift(run);
      } else {
        run.status = "running";
        run.updated_at = "2026-12-19T13:00:00Z";
      }
      streamRunId = run.id;
      streamMode = String(plan.mode);
      return {
        job_id: "stream-job-1",
        mode: plan.mode,
        reason: plan.reason,
        plan,
        run,
      };
    }
    if (op === "thread_stream_poll") {
      const cursor = Number(payload.cursor ?? 0);
      if (cursor === 0) {
        return {
          job_id: payload.job_id,
          status: "running",
          updates: [
            {
              jsonrpc: "2.0",
              method: "session/update",
              params: {
                sessionId: "acp-stream",
                update: {
                  sessionUpdate: "agent_message_chunk",
                  content: { type: "text", text: "streamed " },
                },
              },
            },
          ],
          next_cursor: 1,
        };
      }
      if (cursor === 1) {
        return {
          job_id: payload.job_id,
          status: "running",
          updates: [
            {
              jsonrpc: "2.0",
              method: "session/update",
              params: {
                sessionId: "acp-stream",
                update: {
                  sessionUpdate: "agent_message_chunk",
                  content: { type: "text", text: "answer" },
                },
              },
            },
          ],
          next_cursor: 2,
        };
      }
      const run = streamRunId ? runs.find((candidate) => candidate.id === streamRunId) : undefined;
      if (run) {
        run.status = "idle";
        run.updated_at = "2026-12-19T13:05:00Z";
      }
      return {
        job_id: payload.job_id,
        status: "done",
        updates: [],
        next_cursor: 2,
        result: {
          mode: streamMode,
          session_id: run?.session_id ?? "acp-sess-1",
          run,
        },
      };
    }
    if (op === "thread_continue_plan") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const plan = planForContinue(thread, payload);
      return { plan, mode: plan.mode, reason: plan.reason };
    }
    if (op === "thread_share") {
      const thread = findThread(String(payload.thread));
      if (!thread) throw new Error("not_found: unknown thread");
      const versionId = String(payload.version ?? thread.head_version);
      const scope = `version:${thread.id}@${versionId}`;
      const digest = "a".repeat(64);
      if (payload.confirm === true) {
        return {
          status: "created",
          mode: payload.mode ?? "hosted",
          id: "cap-web-new",
          url: "https://share.example/new",
          scope,
          digest: payload.preview ?? digest,
          thread: thread.id,
          version: versionId,
          record_count: 2,
          attachment_count: 1,
          redactions: 3,
          include_attachments: payload.include_attachments !== false,
          fixed_snapshot: true,
        };
      }
      return {
        status: "preview",
        scope,
        digest,
        thread: thread.id,
        version: versionId,
        record_count: 2,
        attachment_count: 1,
        redactions: 3,
        warnings: [],
        include_attachments: payload.include_attachments !== false,
        fixed_snapshot: true,
        confirmation: { required: true, preview: digest },
      };
    }
    if (op === "thread_sync") {
      return {
        direction: "both",
        remote: "file:///tmp/sivtr-cloud",
        generation: 9,
        pull: {
          added: 2,
          fast_forwarded: 1,
          forked: 1,
          threads: [
            { thread: "thread-live", status: "fast_forwarded", remote_head: HASH(1) },
            { thread: "thread-fork", status: "diverged", fork_thread: "fork-9" },
          ],
        },
        push: { generation: 9, threads: [{ thread: "thread-live", status: "unchanged" }] },
      };
    }
    throw new Error(`unexpected thread op ${String(op)}`);
  }

  const cloudStatusJson = () =>
    options.cloudConfigured === false
      ? JSON.stringify(null)
      : JSON.stringify({
          generation: 7,
          local_sessions: 2,
          remote_sessions: 2,
          missing: [],
          changed: [],
          remote: "file:///tmp/sivtr-cloud",
          device_id: "device-1",
          created_at: "2026-12-19T10:00:00Z",
          logical_bytes: 4096,
          stored_bytes: 2048,
          unique_chunks: 3,
        });

  const backend = async (requestJson: string): Promise<string> => {
    const request = JSON.parse(requestJson) as unknown;
    if (typeof request === "string") {
      if (request === "ConfigRead") return JSON.stringify({ text: "" });
      if (request === "SystemInfo") {
        return JSON.stringify({
          home: "/home/dev/.sivtr",
          archiveDb: "/home/dev/.sivtr/cache/archive.db",
          archiveBytes: 4096,
          configPath: "/home/dev/.sivtr/config.toml",
          cloudConfigPath: "/home/dev/.sivtr/cloud.toml",
          hasConfig: true,
          hasCloud: true,
          s3: { region: null, endpoint: null, hasAccessKey: false, hasSecretKey: false, hasSessionToken: false },
          cloudSettings: { credentialProfile: null, s3Region: null, s3Endpoint: null },
          stats: { records: 18, workspaces: 1 },
        });
      }
      if (request === "StorageStatus") {
        return JSON.stringify({
          storage: {
            total_bytes: 8192,
            reclaimable_bytes: 1024,
            archive: { database_bytes: 4096, reclaimable_bytes: 512 },
            cache: { bm25_bytes: 1024, listing_bytes: 512 },
            offloaded_sessions: [],
          },
        });
      }
      if (request === "CloudStatus") {
        return cloudStatusJson();
      }
      if (request === "CloudSetupStatus") {
        if (options.cloudConfigured === false) {
          return JSON.stringify({
            configured: false,
            remote: null,
            key_file: "/home/dev/.sivtr/cloud.key",
            key_configured: false,
            key_fingerprint: null,
            credential_profile: null,
            s3_region: null,
            s3_endpoint: null,
            include_attachments: true,
            device_id: "device-1",
            config_path: "/home/dev/.sivtr/cloud.toml",
          });
        }
        return JSON.stringify({
          configured: true,
          remote: "file:///tmp/cloud",
          key_file: "/home/dev/.sivtr/cloud.key",
          key_configured: true,
          key_fingerprint: "0123456789abcdef",
          credential_profile: null,
          s3_region: null,
          s3_endpoint: null,
          include_attachments: true,
          device_id: "device-1",
          config_path: "/home/dev/.sivtr/cloud.toml",
        });
      }
      throw new Error(`unexpected daemon request ${request}`);
    }
    if (typeof request === "object" && request !== null && "Thread" in request) {
      const envelope = (request as { Thread: { request: JsonObject } }).Thread;
      return JSON.stringify(handleThread(envelope.request));
    }
    if (typeof request === "object" && request !== null) {
      const record = request as JsonObject;
      if ("CloudStatus" in record) return cloudStatusJson();
      if ("CredentialsStatus" in record) {
        const status = record.CredentialsStatus as { profile: string };
        return JSON.stringify({ profile: status.profile, configured: false });
      }
      if ("ConfigWrite" in record) return JSON.stringify({ saved: true });
      if ("StorageAction" in record) return JSON.stringify({ ok: true });
      if ("CloudSetupApply" in record) {
        cloudCalls.push(record);
        const input = record.CloudSetupApply as { remote: string };
        return JSON.stringify({
          configured: true,
          remote: input.remote,
          key_file: "/home/dev/.sivtr/cloud.key",
          key_configured: true,
          key_fingerprint: "0123456789abcdef",
          credential_profile: null,
          s3_region: null,
          s3_endpoint: null,
          include_attachments: true,
          device_id: "device-1",
          config_path: "/home/dev/.sivtr/cloud.toml",
        });
      }
      if ("CloudTest" in record) {
        return JSON.stringify({
          objects: 2,
          stored_bytes: 2048,
          write_ok: true,
          read_ok: true,
          delete_ok: true,
        });
      }
    }
    throw new Error(`unexpected daemon request ${requestJson}`);
  };

  return { calls, cloudCalls, state, modules: { "sivtr-native": { "Backend.request": backend } } };
}

test("opens on unified Threads with workspace navigation, no Space layer, and numbers from #1", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:threads-screen");
  await app.waitFor("id:thread-detail");
  await app.waitFor("text:Fix the overview");
  await app.waitFor("id:workspace-nav-demo");

  expect(app.shows("id:app-sidebar")).toBe(true);
  expect(app.shows("id:nav-threads")).toBe(true);
  expect(app.shows("id:workspace-nav-all")).toBe(true);
  expect(app.shows("id:workspace-nav-demo")).toBe(true);
  expect(app.shows("id:nav-replica")).toBe(true);
  expect(app.shows("id:nav-policy")).toBe(true);
  expect(app.shows("id:nav-library")).toBe(false);
  expect(app.shows("id:nav-shares")).toBe(false);
  expect(app.shows("id:nav-cloud")).toBe(false);
  expect(app.shows("id:nav-settings")).toBe(true);
  expect(app.shows("id:thread-list")).toBe(true);
  expect(app.shows("id:thread-detail")).toBe(true);
  expect(app.layout("id:thread-list-pane")?.width ?? 0).toBeGreaterThan(240);
  expect(app.layout("id:thread-detail")?.width ?? 0).toBeGreaterThan(300);
  expect(app.layout("id:app-sidebar")?.height ?? 0).toBeGreaterThan(600);

  expect(app.texts()).not.toContain("sivtr");
  const texts = app.texts();
  expect(texts).toContain("All Threads");
  expect(texts).toContain("Workspaces");
  expect(texts).toContain("All workspaces");
  expect(texts).toContain("demo");
  expect(texts).toContain("Threads");
  expect(texts).toContain("Replica");
  expect(texts).toContain("Policy & keys");
  expect(texts).toContain("Settings");
  expect(texts).not.toContain("Spaces");
  expect(texts).not.toContain("Space settings");
  expect(texts).not.toContain("Library");
  expect(texts).not.toContain("Open Studio");

  expect(texts.indexOf("#1")).toBeGreaterThanOrEqual(0);
  expect(texts.indexOf("#1")).toBeLessThan(texts.indexOf("#2"));
  expect(texts).not.toContain("#0");
  expect(texts.join("\n")).toContain("Inspect the patch");
  expect(texts.join("\n")).toContain("handled: Inspect the patch");

  await app.waitFor("id:run-banner");
  const runTexts = app.texts().join("\n");
  expect(runTexts).toContain("Agent Run");
  expect(runTexts).toContain("acp-sess-1");
  expect(runTexts).toContain("/home/dev/demo/app");

  await app.press("id:thread-row-thread-fork");
  await app.waitUntil(() => app.texts().join("\n").includes("Review the patch"));
  await app.waitFor("text:No agent Run yet");
  const unbound = app.texts().join("\n");
  expect(unbound).toContain("new agent session");
  expect(unbound).toContain("diagram.png");
  expect(unbound.indexOf("#1")).toBeGreaterThanOrEqual(0);
  expect(unbound.indexOf("#1")).toBeLessThan(unbound.indexOf("#2"));
});

test("Thread list and Turn timeline switch pages with Prev/Next controls", async () => {
  const { calls, modules } = fixture({ extraThreads: 30, manyTurns: true });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-list-count");
  await app.waitFor("text:Showing 1–25 of 31 Thread(s)");
  await app.waitFor("text:Page 1 of 2");
  expect(app.texts().join("\n")).toContain("Showing 1–20 of 25 Turn(s)");
  expect(app.texts().join("\n")).toContain("Page 1 of 2");
  expect(
    calls.some(
      (call) =>
        call.op === "thread_list" &&
        Number(call.offset) === 0 &&
        Number(call.limit) === 25,
    ),
  ).toBe(true);
  expect(app.shows("id:load-more-threads")).toBe(false);
  expect(app.shows("id:load-more-turns")).toBe(false);

  await app.press("id:turn-page-next");
  await app.waitFor("text:Showing 21–25 of 25 Turn(s)");
  await app.waitFor("id:turn-page-info");
  expect(app.texts().join("\n")).toContain("Page 2 of 2");
  expect(
    calls.some(
      (call) =>
        call.op === "thread_show" &&
        Number(call.turn_offset) === 20 &&
        Number(call.turn_limit) === 20,
    ),
  ).toBe(true);
  const texts = app.texts();
  expect(texts).toContain("#21");
  expect(texts).toContain("#25");
  expect(texts).not.toContain("#1");

  await app.press("id:thread-page-next");
  await app.waitFor("text:Showing 26–31 of 31 Thread(s)");
  expect(calls.some((call) => call.op === "thread_list" && Number(call.offset) === 25)).toBe(true);
});

test("Run banner, pinning and continue planning include node, cwd, provider, command and prompt", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:run-banner");
  await app.waitFor("text:Agent Run");
  expect(app.texts().join("\n")).toContain("acp-sess-1");

  await app.press("id:thread-pin");
  await app.waitUntil(() =>
    calls.some((call) => call.op === "thread_update" && call.pinned === false),
  );

  await app.press("id:thread-continue");
  await app.waitFor("text:Resume agent session");
  expect(app.texts().join("\n")).toContain("Latest Run: codex / acp-sess-1");
  await app.type("id:continue-command", "codex-acp --stdio");
  await app.type("id:continue-prompt", "continue with the next patch");
  await app.press("id:continue-consent");
  await app.press("id:continue-plan");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_continue_plan"));
  const planCall = calls.find((call) => call.op === "thread_continue_plan");
  expect(planCall?.provider).toBe("codex");
  expect(planCall?.command).toEqual(["codex-acp", "--stdio"]);
  expect(planCall?.prompt).toBe("continue with the next patch");
  expect(planCall?.node).toBe("local");
  expect(planCall?.cwd).toBe("/home/dev/demo/app");
  await app.waitFor("id:continue-plan-result");
});

test("Thread messages render Markdown and math", async () => {
  const { modules } = fixture({ richText: true });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-detail");
  await app.waitFor("id:message-markdown");
  const rendered = app.texts().join("\n");
  expect(rendered).toContain("Summary");
  expect(rendered).toContain("bold");
  expect(rendered).toContain("code");
  expect(rendered).toContain("E = mc²");
});

test("live ACP continuation streams updates into the Workline", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-detail");
  await app.waitFor("text:Fix the overview");

  await app.press("id:thread-continue");
  await app.waitFor("text:Resume agent session");
  await app.type("id:continue-command", "codex-acp --stdio");
  await app.type("id:continue-prompt", "stream the next patch");
  await app.press("id:continue-consent");
  await app.press("id:continue-stream-start");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_continue_stream_start"));
  const startCall = calls.find((call) => call.op === "thread_continue_stream_start");
  expect(startCall?.command).toEqual(["codex-acp", "--stdio"]);
  expect(startCall?.prompt).toBe("stream the next patch");
  expect(startCall?.consent).toBe(true);
  await app.waitFor("id:stream-panel");
  await app.waitFor("text:streamed answer");
  await app.waitUntil(() => app.texts().join("\n").includes("Turn committed to this Thread"));
  expect(
    calls.some(
      (call) => call.op === "thread_stream_poll" && Number(call.cursor) === 0,
    ),
  ).toBe(true);
  expect(
    calls.some(
      (call) => call.op === "thread_stream_poll" && Number(call.cursor) === 1,
    ),
  ).toBe(true);
});

test("narrow desktop width keeps Thread detail reachable with a back button", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1000, height: 820, modules });
  await app.waitFor("id:thread-list");
  await app.press("id:thread-row-thread-live");
  await app.waitFor("id:thread-detail");
  expect(app.shows("id:thread-back")).toBe(true);
  expect(app.texts().join("\n")).toContain("Inspect the patch");
  await app.press("id:thread-back");
  await app.waitFor("id:thread-list");
});

test("unconfigured cloud shows local state without cloud-backed or pending labels", async () => {
  const { modules } = fixture({ cloudConfigured: false });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:threads-screen");
  await app.waitFor("id:thread-detail");
  await app.waitFor("id:run-banner");
  const texts = app.texts().join("\n");
  expect(texts).not.toContain("cloud-backed");
  expect(texts).not.toContain("pending");
  await app.press("id:nav-replica");
  await app.waitFor("id:replica-no-cloud");
  const replicaTexts = app.texts().join("\n");
  expect(replicaTexts).toContain("Cloud sync not configured");
  expect(replicaTexts).toContain("local only");
});

test("multi-Thread Turn selection composes a new Thread from selected Turns", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-detail");
  await app.waitFor("text:Fix the overview");

  await app.press("id:turn-select-turn-1");
  await app.waitFor("id:selection-bar");
  await app.waitFor("text:1 Turn(s) · 1 Thread(s)");

  await app.press("id:thread-row-thread-fork");
  await app.waitFor("text:Review the patch");
  await app.press("id:turn-select-turn-file");
  await app.waitFor("text:2 Turn(s) · 2 Thread(s)");

  await app.press("id:selection-compose");
  await app.waitFor("text:Compose Thread from selection");
  await app.type("id:selection-compose-title", "Mixed context");
  await app.press("id:selection-compose-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_compose"));
  const composeCall = calls.find((call) => call.op === "thread_compose");
  expect(composeCall?.title).toBe("Mixed context");
  const sources = composeCall?.sources as JsonObject[];
  expect(sources).toHaveLength(2);
  expect(sources.some((source) => source.thread === "thread-live")).toBe(true);
  expect(sources.some((source) => source.thread === "thread-fork")).toBe(true);
  await app.waitFor("text:Mixed context");
  expect(app.shows("id:selection-bar")).toBe(false);
});

test("selection share creates a snapshot Thread and opens Share; selection merge targets a Thread", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-detail");
  await app.waitFor("text:Fix the overview");

  await app.press("id:turn-select-turn-1");
  await app.waitFor("id:selection-share");
  await app.press("id:selection-share");
  await app.waitFor("text:Snapshot & share selection");
  await app.press("id:selection-compose-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_compose"));
  await app.waitFor("id:thread-share");
  expect(app.texts().join("\n")).toContain("Version-scoped snapshot share");
  await app.press("id:share-close");

  await app.press("id:thread-row-thread-live");
  await app.waitFor("text:Fix the overview");
  await app.press("id:turn-select-turn-1");
  await app.press("id:thread-row-thread-fork");
  await app.waitFor("text:Review the patch");
  await app.press("id:turn-select-turn-1");
  await app.press("id:selection-merge");
  await app.waitFor("text:Merge selection into Thread");
  expect(app.texts().join("\n")).toContain("Turns selected from the target Thread itself are skipped");
  await app.press("id:selection-merge-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_merge"));
  const mergeCall = calls.filter((call) => call.op === "thread_merge").at(-1);
  expect(mergeCall?.thread).toBe("thread-fork");
  const mergedSources = mergeCall?.sources as JsonObject[];
  expect(mergedSources).toHaveLength(1);
  expect(mergedSources[0]?.thread).toBe("thread-live");
});

test("Thread list groups Main and collapsible workspace Threads with multi-select filtering", async () => {
  const { calls, modules } = fixture({ importedThreads: 2, multiWorkspace: true });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-list");
  await app.waitFor("text:Fix the overview");
  const initial = app.texts().join("\n");
  expect(initial).toContain("MAIN");
  expect(initial).toContain("Imported session 1");
  expect(initial).not.toContain("Worklines");
  expect(initial).not.toContain("LIVE ON THIS DEVICE");
  expect(initial.split("\n")).not.toContain("imported");
  expect(initial.split("\n")).not.toContain("bound");
  expect(app.shows("id:main-section-header")).toBe(true);
  expect(app.shows("id:threads-section-header")).toBe(true);
  expect(app.shows("id:thread-live-indicator-thread-live")).toBe(true);
  expect(app.shows("id:workspace-group-demo")).toBe(true);
  expect(app.shows("id:workspace-group-other")).toBe(true);

  await app.press("id:threads-section-toggle");
  await app.waitUntil(() => !app.shows("id:workspace-group-demo"));
  expect(app.shows("id:workspace-group-other")).toBe(false);
  expect(app.shows("id:thread-live-indicator-thread-live")).toBe(true);
  await app.press("id:threads-section-toggle");
  await app.waitFor("id:workspace-group-demo");

  await app.press("id:workspace-toggle-demo");
  await app.waitUntil(() => !app.texts().join("\n").includes("Imported session 1"));
  expect(app.texts().join("\n")).toContain("Review the patch");
  await app.press("id:workspace-toggle-demo");
  await app.waitFor("text:Imported session 1");

  await app.press("id:thread-row-thread-fork");
  await app.waitFor("text:Review the patch");
  await app.press("id:threads-section-toggle");
  await app.waitUntil(() => !app.shows("id:workspace-group-demo"));
  expect(app.shows("id:thread-row-thread-fork")).toBe(true);
  expect(app.shows("id:thread-row-thread-imported-1")).toBe(false);
  await app.press("id:threads-section-toggle");
  await app.waitFor("id:workspace-group-demo");

  await app.press("id:workspace-filter");
  await app.waitFor("id:workspace-option-demo");
  await app.press("id:workspace-option-demo");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        call.op === "thread_list" &&
        Array.isArray(call.workspaces) &&
        (call.workspaces as string[]).length === 1 &&
        (call.workspaces as string[])[0] === "other",
    ),
  );
  await app.waitUntil(() => !app.texts().join("\n").includes("Imported session 1"));
  expect(app.texts().join("\n")).toContain("Review the patch");

  await app.press("id:workspace-all");
  await app.waitFor("text:Imported session 1");
});

test("sidebar toggle is available on Threads and Settings and Settings nav stays fixed", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:threads-screen");
  await app.waitFor("id:thread-detail");
  expect(app.shows("id:sidebar-toggle")).toBe(true);
  await app.press("id:sidebar-toggle");
  await app.waitUntil(() => !app.shows("id:app-sidebar"));
  expect(app.shows("id:sidebar-toggle")).toBe(true);
  await app.press("id:sidebar-toggle");
  await app.waitFor("id:app-sidebar");

  await app.press("id:nav-settings");
  await app.waitFor("id:settings-screen");
  await app.waitFor("id:settings-nav");
  expect(app.shows("id:sidebar-toggle")).toBe(true);
  const screen = app.layout("id:settings-screen");
  const nav = app.layout("id:settings-nav");
  expect(screen).not.toBeNull();
  expect(nav).not.toBeNull();
  expect(Math.abs((nav?.y ?? 9999) - (screen?.y ?? 0))).toBeLessThan(2);
  expect((nav?.height ?? 0)).toBeGreaterThanOrEqual((screen?.height ?? 0) - 2);

  await app.press("id:sidebar-toggle");
  await app.waitUntil(() => !app.shows("id:app-sidebar"));
  expect(app.shows("id:sidebar-toggle")).toBe(true);
});

test("Main and Threads section headers stick while the Thread list scrolls", async () => {
  const { modules } = fixture({ extraThreads: 24 });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-list");
  await app.waitFor("text:Extra Thread 1");
  const scroll = app.layout("id:thread-list-scroll");
  expect(scroll).not.toBeNull();
  await app.scroll("id:thread-list-scroll", 600);
  const header = app.layout("id:threads-section-header");
  expect(header).not.toBeNull();
  expect(Math.abs((header?.y ?? 9999) - (scroll?.y ?? 0))).toBeLessThan(4);
  expect(app.shows("id:main-section-header")).toBe(true);
});

test("fork, versions/history, restore, merge and Studio edits call the Thread core", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-detail");
  await app.waitFor("text:Fix the overview");

  await app.press("text:Versions");
  await app.waitFor("id:thread-versions");
  await app.waitFor("id:version-graph");
  expect(app.shows("id:version-graph-canvas")).toBe(true);
  const versionsTexts = app.texts().join("\n");
  expect(versionsTexts).toContain("Head");
  expect(versionsTexts).toContain("Merge");
  expect(versionsTexts).toContain("release");
  expect(versionsTexts).toContain("note");

  await app.press("id:restore-version-20000000");
  await app.waitFor("text:Restore earlier Version?");
  await app.press("text:Restore Version");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_restore"));
  expect(
    calls.some(
      (call) =>
        call.op === "thread_restore" &&
        typeof call.version === "string" &&
        call.version.length === 64,
    ),
  ).toBe(true);

  await app.press("id:thread-fork");
  await app.waitFor("text:Fork Thread");
  await app.type("id:fork-title", "Branch experiment");
  await app.press("id:fork-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_fork"));
  expect(
    calls.some(
      (call) => call.op === "thread_fork" && call.title === "Branch experiment",
    ),
  ).toBe(true);

  await app.press("id:thread-merge");
  await app.waitFor("text:Merge / cherry-pick Turns");
  await app.type("id:merge-source", "thread-fork");
  await app.type("id:merge-turns", "turn-1");
  await app.press("id:merge-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_merge"));
  const mergeCall = calls.find((call) => call.op === "thread_merge");
  expect(Array.isArray(mergeCall?.sources)).toBe(true);

  await app.press("id:thread-edit");
  await app.waitFor("id:thread-studio");
  const studioTexts = app.texts().join("\n");
  expect(studioTexts).toContain("Thread Studio");
  expect(studioTexts).toContain("derived_from");
  await app.type("id:studio-turn-id", "turn-1");
  await app.press("id:studio-apply-edit");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_edit"));
  expect(
    calls.some(
      (call) =>
        call.op === "thread_edit" &&
        call.turn_id === "turn-1" &&
        Array.isArray(call.edits),
    ),
  ).toBe(true);
});

test("Version snapshot share previews redacted disclosure and confirms the exact digest", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-detail");
  await app.press("id:thread-share-open");
  await app.waitFor("id:thread-share");
  const shareTexts = app.texts().join("\n");
  expect(shareTexts).toContain("Version-scoped snapshot share");
  expect(shareTexts).toContain("redacted before bytes leave");
  expect(shareTexts).toContain("server-side decrypted");

  await app.press("id:share-preview");
  await app.waitFor("id:share-preview-panel");
  const previewTexts = app.texts().join("\n");
  expect(previewTexts).toContain("Frozen snapshot");
  expect(previewTexts).toContain("3 redaction(s)");
  expect(previewTexts).toContain("a".repeat(64));
  const previewCall = calls.find((call) => call.op === "thread_share");
  expect(previewCall?.confirm).toBeUndefined();

  await app.press("id:share-create");
  await app.waitFor("text:Create fixed Version snapshot share?");
  const dialogTexts = app.texts().join("\n");
  expect(dialogTexts).toContain("frozen at this Version");
  await app.press("text:Create hosted link");
  await app.waitFor("id:share-created-panel");
  const confirmCall = calls.filter((call) => call.op === "thread_share").at(-1);
  expect(confirmCall?.confirm).toBe(true);
  expect(confirmCall?.preview).toBe("a".repeat(64));
  expect(typeof confirmCall?.version).toBe("string");
  expect(app.texts().join("\n")).toContain("https://share.example/new");
});

test("Replica, policy sections and new Thread creation use Thread APIs", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:threads-screen");

  await app.press("id:nav-replica");
  await app.waitFor("id:space-replica");
  const replicaCopy = app.texts().join("\n");
  expect(replicaCopy).toContain("Space replica state");
  expect(replicaCopy).toContain("never uses last-writer-wins");
  await app.press("id:replica-sync");
  await app.waitFor("id:replica-result");
  expect(calls.some((call) => call.op === "thread_sync" && call.direction === "both")).toBe(true);
  const resultTexts = app.texts().join("\n");
  expect(resultTexts).toContain("generation 9");
  expect(resultTexts).toContain("forked 1");

  await app.press("id:nav-policy");
  await app.waitFor("id:space-settings");
  const settingsTexts = app.texts().join("\n");
  expect(settingsTexts).toContain("Members & roles");
  expect(settingsTexts).toContain("Cloud sync & replica");
  expect(settingsTexts).toContain("Retention");
  expect(settingsTexts).toContain("Keys");
  await app.press("text:Local-only");
  await app.press("id:space-policy-save");
  await app.waitUntil(() => calls.some((call) => call.op === "space_set_policy"));
  expect(calls.some((call) => call.op === "space_set_policy" && call.policy === "local-only")).toBe(true);

  await app.press("id:nav-threads");
  await app.waitFor("id:thread-list");
  await app.press("id:new-thread");
  await app.waitFor("text:New Thread");
  await app.type("id:new-thread-title", "Fresh Thread");
  await app.type("id:new-thread-text", "start here");
  await app.press("id:new-thread-submit");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_create"));
  expect(
    calls.some(
      (call) =>
        call.op === "thread_create" &&
        call.title === "Fresh Thread" &&
        call.text === "start here",
    ),
  ).toBe(true);

  await app.press("id:nav-settings");
  await app.waitFor("id:settings-screen");
  expect(app.texts().join("\n")).toContain("Cloud");
});

test("Settings configures cloud remote and generates the library key through the daemon", async () => {
  const { cloudCalls, modules } = fixture({ cloudConfigured: false });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:thread-detail");
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-screen");
  await app.waitFor("id:cloud-remote");
  await app.type("id:cloud-remote", "file:///tmp/new-cloud");
  await app.press("id:cloud-apply");
  await app.waitUntil(() =>
    cloudCalls.some(
      (call) =>
        "CloudSetupApply" in call &&
        (call.CloudSetupApply as JsonObject).remote === "file:///tmp/new-cloud",
    ),
  );
  const apply = cloudCalls.find((call) => "CloudSetupApply" in call)?.CloudSetupApply as JsonObject;
  expect(apply.generate_key_if_missing).toBe(true);
  expect(app.shows("id:cloud-key-generate")).toBe(true);
});
