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
  head_version: string;
  title: string;
  labels: string[];
  tags: string[];
  project: string;
  workspace_key?: string;
  workspace_path?: string;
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
      policy: "cloud-backed",
      sync_state: "synced",
      created_by: "local",
      created_at: "2026-12-19T10:00:00Z",
      updated_at: "2026-12-19T10:00:00Z",
      turns,
      versions,
    },
    {
      id: "thread-fork",
      head_version: HASH(3),
      title: "Review the patch",
      labels: [],
      tags: [],
      project: options.multiWorkspace ? "other" : "demo",
      workspace_key: options.multiWorkspace ? "other" : "demo",
      forked_from: { thread_id: "thread-live", version_id: HASH(1) },
      archived: false,
      deleted: false,
      policy: "cloud-backed",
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
      head_version: HASH(100 + index),
      title: `Extra Thread ${index + 1}`,
      labels: [],
      tags: [],
      project: "demo",
      workspace_key: "demo",
      forked_from: null,
      archived: false,
      deleted: false,
      policy: "cloud-backed",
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
      head_version: HASH(200 + index),
      title: `Imported session ${index + 1}`,
      labels: [],
      tags: [],
      project: "demo",
      workspace_key: "demo",
      forked_from: null,
      archived: false,
      deleted: false,
      policy: "cloud-backed",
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
  return { threads };
}

function fixture(options: {
  extraThreads?: number;
  manyTurns?: boolean;
  cloudConfigured?: boolean;
  importedThreads?: number;
  multiWorkspace?: boolean;
  richText?: boolean;
  attention?: {
    activities?: JsonObject[];
    requests?: JsonObject[];
    policies?: Record<string, string>;
  };
  agents?: JsonObject[];
  actionTurn?: boolean;
  hangStream?: boolean;
} = {}) {
  const state = baseFixture(options);
  if (options.actionTurn) {
    const turn = state.threads[0]?.turns[0];
    const value = turn?.items[0]?.value as
      | { parts?: JsonObject[] }
      | undefined;
    if (value?.parts) {
      value.parts.push(
        { seq: 3, kind: "action", actor: "agent", target: "shell", input: "cargo test --workspace", status: "failed" },
        { seq: 4, kind: "action", actor: "agent", target: "tool: apply_patch", input: "patch", status: "completed" },
      );
    }
  }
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
      workspace_path: thread.workspace_path ?? "/home/dev/demo/app",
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

  const tasks: {id:string; title:string; done:boolean; threads:string[]}[] = [];
  const activities: JsonObject[] = [...(options.attention?.activities ?? [])];
  const requests: JsonObject[] = [...(options.attention?.requests ?? [])];
  const policies: Record<string, string> = { ...(options.attention?.policies ?? {}) };
  const terminals: Record<string, { text: string; done: boolean }> = {};
  const cancelledJobs = new Set<string>();
  function nextActivitySeq(): number {
    return activities.reduce((max, item) => Math.max(max, Number(item.seq ?? 0)), 0) + 1;
  }
  function handleThread(payload: JsonObject): JsonObject {
    calls.push(payload);
    const op = payload.op;
    if (op === "agent_catalog") {
      return {
        op,
        agents: options.agents ?? [
          {
            id: "claude",
            name: "Claude Code",
            provider: "claude",
            description: "Anthropic's Claude Code agent using the existing local sign-in.",
            status: "ready",
            auth: "signed_in",
            command: ["bunx", "@agentclientprotocol/claude-agent-acp"],
            source: "bunx",
            hint: "The ACP adapter runs through bunx; the first launch may download it.",
          },
          {
            id: "opencode",
            name: "OpenCode",
            provider: "opencode",
            description: "OpenCode server with its native ACP endpoint.",
            status: "sign_in",
            auth: "signed_out",
            command: ["opencode", "acp"],
            source: "native",
            hint: "Run `opencode auth login` in a terminal, then Refresh.",
          },
          {
            id: "cursor",
            name: "Cursor Agent",
            provider: "cursor",
            description: "Cursor CLI with its native ACP endpoint.",
            status: "not_installed",
            auth: "unknown",
            command: [],
            source: null,
            hint: "Install the Cursor CLI (`cursor-agent`) and make it available on PATH.",
          },
        ],
      };
    }
    if (op === 'attention_snapshot') return {activities, requests, policies, tasks};
    if (op === 'attention_task_activity') {
      const task = tasks.find(item => item.id === payload.id);
      return { activities: activities.filter(a => task?.threads.includes(String(a.thread))) };
    }
    if (op === 'thread_search' && payload.source_kind === 'terminal') {
      const hit={thread_id:'thread-fork',thread_title:'Demo shell',version_id:HASH(3),turn_id:'turn-file',position:2,
        ref:'thread/thread-fork@'+HASH(3)+'/turn-file',title:'cargo test --workspace',snippet:'failure in search',
        provenance:{source_kind:'terminal',source_id:'session-1',started_at:'2026-12-01T10:12:00Z'}};
      return {total:1,limit:20,offset:0,hits:[hit],refs:[hit.ref]};
    }
    if (op === 'attention_preview') return {text:'Only the selected turn',digest:'a'.repeat(64)};
    if (op === 'attention_changes') return {
      branch:{name:'feature/search', detached:false, unborn:false},
      staged:[], unstaged:[{path:'query.rs', label:'Modified', code:'M'}], untracked:[],
      diff:{unstaged:{text:'- before\n+ after',truncated:false}},
    };
    if (op === 'attention_answer') {
      const requestId = String(payload.request ?? '');
      const index = requests.findIndex((item) => item.id === requestId);
      if (index < 0) throw new Error('not_found: request is no longer pending');
      const options = requests[index]?.options;
      if (Array.isArray(options) && !options.some((option) => (option as JsonObject).id === payload.option)) {
        throw new Error('invalid_request: unknown option');
      }
      requests.splice(index, 1);
      return {answered: requestId};
    }
    if (op === 'attention_policy') {
      const thread = String(payload.thread ?? '');
      const policy = String(payload.policy ?? '');
      policies[thread] = policy;
      return {policy};
    }
    if (op === 'attention_task') {
      let task = payload.id ? tasks.find((item) => item.id === String(payload.id)) : undefined;
      if (!payload.id) {
        const id = String(tasks.length + 1);
        task = {id, title: String(payload.title ?? ''), done: false, threads: []};
        tasks.unshift(task);
      }
      if (!task) throw new Error('not_found: task');
      if (typeof payload.done === 'boolean') task.done = payload.done;
      if (typeof payload.thread === 'string' && payload.thread) {
        if (payload.unlink === true) {
          task.threads = task.threads.filter((id) => id !== payload.thread);
        } else if (!task.threads.includes(payload.thread)) {
          task.threads.push(payload.thread);
        }
      }
      return {id: task.id};
    }
    if (op === 'terminal_start') {
      if (payload.consent !== true) throw new Error('invalid_request: terminal requires explicit consent');
      const command = Array.isArray(payload.command) ? payload.command.map(String) : [];
      const id = `terminal-${Object.keys(terminals).length + 1}`;
      terminals[id] = {text: `$ ${command.join(' ')}\n`, done: false};
      activities.push({
        id,
        thread: String(payload.thread ?? ''),
        kind: 'terminal',
        title: command.join(' ') || 'terminal',
        state: 'running',
        seq: nextActivitySeq(),
        participant: 'main',
        edges: [],
      });
      return {id};
    }
    if (op === 'terminal_read') {
      const term = terminals[String(payload.id ?? '')];
      if (!term) throw new Error('not_found: terminal session');
      return {text: term.text, done: term.done};
    }
    if (op === 'terminal_input') {
      if (payload.consent !== true) throw new Error('invalid_request: terminal input requires explicit consent');
      const id = String(payload.id ?? '');
      const term = terminals[id];
      if (!term) throw new Error('not_found: terminal session');
      if (term.done) throw new Error('invalid_request: terminal session has ended');
      term.text += `> ${String(payload.text ?? '')}\n`;
      return {id};
    }
    if (op === 'terminal_stop') {
      const id = String(payload.id ?? '');
      const term = terminals[id];
      if (!term) throw new Error('not_found: terminal session');
      term.done = true;
      const activity = activities.find((item) => item.id === id);
      if (activity) activity.state = 'completed';
      return {id, done: true};
    }
    if (op === "thread_list") {
      const query = typeof payload.query === "string" ? payload.query.toLowerCase() : "";
      const base = state.threads.filter(
        (thread) =>
          !query || `${thread.title} ${thread.project} ${thread.labels.join(" ")}`.toLowerCase().includes(query),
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
        if (payload.archived === true && !thread.archived) return false;
        if (payload.archived === false && thread.archived) return false;
        if (payload.archived === undefined && payload.include_archived !== true && thread.archived) {
          return false;
        }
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
        head_version: version.id,
        title: String(payload.title ?? "Untitled Thread"),
        labels: [],
        tags: [],
        project: "demo",
        workspace_key: String(payload.cwd ?? "demo"),
        workspace_path: typeof payload.cwd === "string" ? payload.cwd : "",
        forked_from: null,
          archived: false,
        deleted: false,
        policy: "cloud-backed",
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
    if (op === "thread_continue_stream_cancel") {
      const jobId = String(payload.job_id ?? "");
      cancelledJobs.add(jobId);
      return { cancelled: true, job_id: jobId };
    }
    if (op === "thread_stream_poll") {
      const cursor = Number(payload.cursor ?? 0);
      if (cancelledJobs.has(String(payload.job_id ?? ""))) {
        return {
          job_id: payload.job_id,
          status: "error",
          cancelled: true,
          error: "cancelled by user",
          updates: [],
          next_cursor: cursor,
        };
      }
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
      if (cursor === 1 && !options.hangStream) {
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
      if (options.hangStream && cursor >= 1) {
        return {
          job_id: payload.job_id,
          status: "running",
          updates: [],
          next_cursor: cursor,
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

async function openThreadRoom(
  app: Awaited<ReturnType<typeof open>>,
  id = "thread-live",
) {
  await app.waitFor("id:home-screen");
  if (app.shows(`id:home-thread-${id}`)) {
    await app.press(`id:home-thread-${id}`);
  } else if (app.shows(`id:home-recent-${id}`)) {
    await app.press(`id:home-recent-${id}`);
  } else {
    await app.press("id:nav-threads");
    await app.waitFor("id:thread-list");
    await app.press(`id:thread-row-${id}`);
  }
  await app.waitFor("id:thread-detail");
}

async function openThreadAction(app: Awaited<ReturnType<typeof open>>, testID: string) {
  if (!app.shows("id:room-more-menu")) {
    await app.press("id:room-more");
    await app.waitFor("id:room-more-menu");
  }
  await app.press("id:" + testID);
}

test("opens on Work, Navigator keeps projects and Needs you, and opens Thread Surface from #1", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:home-screen");
  await app.waitFor("id:home-thread-thread-live");

  expect(app.shows("id:app-sidebar")).toBe(true);
  expect(app.shows("id:nav-home")).toBe(true);
  expect(app.shows("id:nav-inbox")).toBe(true);
  expect(app.shows("id:nav-tasks")).toBe(true);
  expect(app.shows("id:nav-threads")).toBe(true);
  expect(app.shows("id:nav-terminal")).toBe(true);
  expect(app.shows("id:nav-replica")).toBe(true);
  expect(app.shows("id:nav-settings")).toBe(true);
  expect(app.shows("id:needs-section")).toBe(true);
  expect(app.shows("id:project-group-demo")).toBe(true);
  expect(app.shows("id:work-thread-thread-live")).toBe(true);
  expect(app.shows("id:nav-library")).toBe(false);
  expect(app.shows("id:nav-shares")).toBe(false);
  expect(app.shows("id:nav-cloud")).toBe(false);
  expect(app.layout("id:app-sidebar")?.height ?? 0).toBeGreaterThan(600);

  const texts = app.texts().join("\n");
  expect(texts).toContain("NEEDS YOU");
  expect(texts).toContain("Pick up where you left off");
  expect(texts).toContain("Fix the overview");
  expect(texts).toContain("Review the patch");
  expect(texts).not.toContain("Spaces");
  expect(texts).not.toContain("Open Studio");

  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:thread-detail");
  await app.waitFor("text:Fix the overview");
  await app.waitFor("id:room-rail");
  expect(app.shows("id:surface-tabs")).toBe(false);
  expect(app.shows("id:surface-focus")).toBe(false);
  expect(app.shows("id:continue-prompt")).toBe(true);
  expect(app.shows("id:thread-context-rail")).toBe(false);
  expect(app.shows("id:thread-runs-rail")).toBe(false);
  expect(app.shows("id:run-banner")).toBe(false);
  expect(app.shows("id:activity-graph")).toBe(true);
  const roomTexts = app.texts().join("\n");
  expect(roomTexts.indexOf("#1")).toBeGreaterThanOrEqual(0);
  expect(roomTexts.indexOf("#1")).toBeLessThan(roomTexts.indexOf("#2"));
  expect(roomTexts).not.toContain("#0");
  expect(roomTexts).toContain("Inspect the patch");
  expect(roomTexts).toContain("handled: Inspect the patch");

  await app.press("id:focus-run-settings");
  await app.waitFor("id:run-banner");
  await app.waitFor("id:continue-command");
  expect(app.texts().join("\n")).toContain("Agent Run");
  expect(app.texts().join("\n")).toContain("acp-sess-1");

  await app.press("id:thread-back");
  await app.waitFor("id:home-screen");
  await app.press("id:home-recent-thread-fork");
  await app.waitFor("id:thread-detail");
  await app.waitUntil(() => app.texts().join("\n").includes("Review the patch"));
  await app.press("id:focus-run-settings");
  await app.waitFor("text:No agent Run yet");
  expect(app.texts().join("\n")).toContain("new agent session");
  expect(app.texts().join("\n")).toContain("diagram.png");
});

test("Thread list and Turn timeline switch pages with Prev/Next controls", async () => {
  const { calls, modules } = fixture({ extraThreads: 30, manyTurns: true });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:home-screen");
  await app.press("id:nav-threads");
  await app.waitFor("id:thread-list-count");
  await app.waitFor("text:Showing 1–25 of 31 Thread(s)");
  await app.waitFor("text:Page 1 of 2");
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

  await app.press("id:thread-page-next");
  await app.waitFor("text:Showing 26–31 of 31 Thread(s)");
  expect(calls.some((call) => call.op === "thread_list" && Number(call.offset) === 25)).toBe(true);

  await app.press("id:nav-home");
  await app.waitFor("id:home-thread-thread-live");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:thread-detail");
  await app.waitFor("text:Showing 1–20 of 25 Turn(s)");
  expect(app.texts().join("\n")).toContain("Page 1 of 2");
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
});

test("Execution settings, pinning and continue planning stay explicit", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  expect(app.shows("id:run-banner")).toBe(false);
  await app.press("id:focus-run-settings");
  await app.waitFor("id:run-banner");
  await app.waitFor("text:Agent Run");
  const bannerTexts = app.texts().join("\n");
  expect(bannerTexts).toContain("acp-sess-1");
  expect(bannerTexts).toContain("codex · session acp-sess-1");
  expect(bannerTexts).toContain("node local · cwd /home/dev/demo/app");

  await app.press("id:room-more");
  await app.waitFor("id:room-more-menu");
  await openThreadAction(app, "thread-pin");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_update" && call.pinned === false));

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
  await openThreadRoom(app);
  await app.waitFor("id:message-markdown");
  const rendered = app.texts().join("\n");
  expect(rendered).toContain("Summary");
  expect(rendered).toContain("bold");
  expect(rendered).toContain("code");
  expect(rendered).toContain("E = mc²");
});

test("Conversation uses T3-style user bubbles, plain assistant rows and grouped activity disclosure", async () => {
  const { modules } = fixture({ actionTurn: true });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("id:user-message");
  await app.waitFor("id:assistant-message");
  expect(app.texts("id:user-message").join("\n")).toContain("Inspect the patch");
  expect(app.texts("id:user-message").join("\n")).not.toContain("handled:");
  expect(app.texts("id:assistant-message").join("\n")).toContain("handled: Inspect the patch");
  expect(app.texts().join("\n")).not.toContain("kept off the mainline");
  await app.waitFor("id:turn-actions-summary-turn-1");
  expect(app.texts("id:turn-actions-summary-turn-1").join(" ")).toBe(
    "Ran 1 command · Edited 1 file · 1 failed",
  );
  expect(app.shows("id:turn-actions-toggle-turn-1")).toBe(true);
  await app.press("id:turn-actions-toggle-turn-1");
  await app.waitUntil(() => app.texts().join("\n").includes("cargo test --workspace"));
  expect(app.texts().join("\n")).toContain("patch");
});

test("live ACP continuation streams updates into the Workline", async () => {  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("text:Fix the overview");

  await app.press("id:focus-run-settings");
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
  await app.waitUntil(() => app.texts().join("\n").includes("Turn committed to this Thread"));
  const pollCursors = calls
    .filter((call) => call.op === "thread_stream_poll")
    .map((call) => Number(call.cursor));
  expect(pollCursors.slice(0, 3)).toEqual([0, 1, 2]);
  expect(calls.some((call) => call.op === "thread_stream_poll" && Number(call.cursor) === 2)).toBe(true);
  await app.waitFor("text:streamed answer");
});

test("Running turn shows Working in the conversation and composer Stop cancels it", async () => {
  const { calls, modules } = fixture({ hangStream: true });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("text:Fix the overview");
  await app.press("id:focus-run-settings");
  await app.type("id:continue-command", "codex-acp --stdio");
  await app.type("id:continue-prompt", "work until stopped");
  await app.press("id:continue-consent");
  await app.press("id:continue-stream-start");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_continue_stream_start"));
  await app.waitFor("id:stream-panel");
  await app.waitFor("id:composer-stop");
  expect(app.texts("id:stream-job-stream-job-1").join("\n")).toContain("Working");
  await app.waitFor("id:stream-markdown");
  expect(app.texts("id:stream-markdown").join(" ")).toContain("streamed");
  await app.press("id:composer-stop");
  await app.waitUntil(() =>
    calls.some(
      (call) => call.op === "thread_continue_stream_cancel" && call.job_id === "stream-job-1",
    ),
  );
  await app.waitUntil(() => app.texts().join("\n").includes("Stream cancelled"));
});

test("narrow desktop width keeps Thread Room reachable with a back button", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1000, height: 820, modules });
  await app.waitFor("id:home-screen");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:thread-detail");
  expect(app.shows("id:thread-back")).toBe(true);
  expect(app.texts().join("\n")).toContain("Inspect the patch");
  await app.press("id:thread-back");
  await app.waitFor("id:home-screen");
});

test("unconfigured cloud shows local state without cloud-backed or pending labels", async () => {
  const { modules } = fixture({ cloudConfigured: false });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.press("id:focus-run-settings");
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
  await openThreadRoom(app);
  await app.waitFor("text:Fix the overview");

  await app.press("id:turn-select-turn-1");
  await app.waitFor("id:selection-bar");
  await app.waitFor("text:1 Turn(s) · 1 Thread(s)");

  await app.press("id:thread-back");
  await app.waitFor("id:home-screen");
  await app.press("id:home-recent-thread-fork");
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
  await openThreadRoom(app);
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

  await app.press("id:nav-home");
  await app.waitFor("id:home-screen");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("text:Fix the overview");
  await app.press("id:turn-select-turn-1");
  await app.press("id:nav-home");
  await app.waitFor("id:home-screen");
  await app.press("id:home-recent-thread-fork");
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
  await app.waitFor("id:home-screen");
  await app.press("id:nav-threads");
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

  if (!app.shows("id:workspace-group-demo")) {
    await app.press("id:threads-section-toggle");
    await app.waitFor("id:workspace-group-demo");
  }
  if (!app.shows("id:thread-row-thread-imported-1")) {
    await app.press("id:workspace-toggle-demo");
    await app.waitFor("id:thread-row-thread-imported-1");
  }
  await app.press("id:threads-section-toggle");
  await app.waitUntil(() => !app.shows("id:workspace-group-demo"));
  expect(app.shows("id:workspace-group-other")).toBe(false);
  expect(app.shows("id:thread-live-indicator-thread-live")).toBe(true);
  await app.press("id:threads-section-toggle");
  await app.waitFor("id:workspace-group-demo");

  await app.press("id:workspace-toggle-demo");
  await app.waitUntil(() => !app.shows("id:thread-row-thread-imported-1"));
  expect(app.texts().join("\n")).toContain("Review the patch");
  await app.press("id:workspace-toggle-demo");
  await app.waitFor("id:thread-row-thread-imported-1");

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
  await app.waitUntil(() => !app.shows("id:thread-row-thread-imported-1"));
  expect(app.shows("id:thread-row-thread-fork")).toBe(true);

  await app.press("id:workspace-all");
  await app.waitFor("id:thread-row-thread-imported-1");
});

test("sidebar toggle is available on Threads and Settings and Settings nav stays fixed", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:home-screen");
  expect(app.shows("id:sidebar-toggle")).toBe(true);
  await app.press("id:nav-threads");
  await app.waitFor("id:thread-list");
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
  await app.waitFor("id:home-screen");
  await app.press("id:nav-threads");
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

test("fork, Version graph history, restore, merge, compose and split call the Thread core", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("text:Fix the overview");

  await openThreadAction(app, "thread-versions-open");
  await app.waitFor("id:thread-versions-modal");
  await app.waitFor("id:version-graph");
  expect(app.shows("id:version-graph-canvas")).toBe(true);
  expect(app.shows("id:version-" + HASH(2))).toBe(true);
  expect(app.shows("id:version-" + HASH(1))).toBe(true);
  const versionsTexts = app.texts().join("\n");
  expect(versionsTexts).toContain("Head");
  expect(versionsTexts).toContain("Merge");
  expect(versionsTexts).toContain("release");
  expect(versionsTexts).toContain("checkpoint");
  expect(versionsTexts).toContain("bookmark:1 note");
  expect(versionsTexts).toContain("cherry-pick one turn");
  expect(versionsTexts).toContain("root version");

  await app.press("id:restore-version-20000000");
  await app.waitFor("text:Restore earlier Version?");
  await app.press("text:Restore Version");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_restore"));
  expect(
    calls.some(
      (call) =>
        call.op === "thread_restore" &&
        call.thread === "thread-live" &&
        call.version === HASH(2),
    ),
  ).toBe(true);

  await openThreadAction(app, "thread-merge");
  await app.waitFor("text:Merge / cherry-pick Turns");
  await app.type("id:merge-source", "thread-fork");
  await app.type("id:merge-turns", "turn-1");
  await app.press("id:merge-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_merge"));
  const mergeCall = calls.find((call) => call.op === "thread_merge");
  expect(Array.isArray(mergeCall?.sources)).toBe(true);
  expect((mergeCall?.sources as JsonObject[])[0]?.thread).toBe("thread-fork");
  expect((mergeCall?.sources as JsonObject[])[0]?.turns).toEqual(["turn-1"]);

  await openThreadAction(app, "thread-compose");
  await app.waitFor("id:compose-sources");
  await app.type("id:compose-title", "Composed next");
  await app.press("id:compose-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_compose"));
  const composeCall = calls.find((call) => call.op === "thread_compose");
  expect(composeCall?.title).toBe("Composed next");
  expect((composeCall?.sources as JsonObject[])[0]?.thread).toBe("thread-live");
  await app.waitFor("text:Composed next");

  await app.press("id:nav-home");
  await app.waitFor("id:home-screen");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:thread-detail");
  await openThreadAction(app, "thread-split");
  await app.waitFor("text:Split Version into new Thread");
  await app.type("id:split-turns", "turn-1");
  await app.type("id:split-title", "Split branch");
  await app.press("id:split-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_split"));
  const splitCall = calls.find((call) => call.op === "thread_split");
  expect(splitCall?.thread).toBe("thread-live");
  expect(splitCall?.turns).toEqual(["turn-1"]);
  expect(splitCall?.title).toBe("Split branch");
  await app.waitFor("text:Split branch");

  await app.press("id:nav-home");
  await app.waitFor("id:home-screen");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:thread-detail");
  await openThreadAction(app, "thread-fork");
  await app.waitFor("text:Fork Thread");
  await app.type("id:fork-title", "Branch experiment");
  await app.press("id:fork-confirm");
  await app.waitUntil(() => calls.some((call) => call.op === "thread_fork"));
  expect(
    calls.some(
      (call) => call.op === "thread_fork" && call.title === "Branch experiment",
    ),
  ).toBe(true);
  await app.waitFor("text:Branch experiment");
});

test("Version snapshot share previews redacted disclosure and confirms the exact digest", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await openThreadAction(app, "thread-share-open");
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

test("Replica sync and new Thread creation use Thread APIs", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:home-screen");

  await app.press("id:nav-replica");
  await app.waitFor("id:replica-panel");
  const replicaCopy = app.texts().join("\n");
  expect(replicaCopy).toContain("Replica state");
  expect(replicaCopy).toContain("never uses last-writer-wins");
  await app.press("id:replica-sync");
  await app.waitFor("id:replica-result");
  expect(calls.some((call) => call.op === "thread_sync" && call.direction === "both")).toBe(true);
  const resultTexts = app.texts().join("\n");
  expect(resultTexts).toContain("generation 9");
  expect(resultTexts).toContain("forked 1");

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
  await app.waitFor("id:home-screen");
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


test('Inbox returns to the interrupted view and tasks stay independent', async () => {
  const {modules, calls} = fixture();
  const app = await open('./App.tsx',{width:1240,height:820,modules});
  await app.waitFor('id:home-screen');
  await app.press('id:nav-inbox');
  await app.waitFor('id:inbox-empty');
  await app.press('id:attention-return');
  await app.waitFor('id:home-screen');
  await app.press('id:nav-tasks');
  await app.waitFor('id:task-title');
  await app.type('id:task-title', 'Resolve the build');
  await app.press('id:task-create');
  await app.waitFor('id:task-toggle-1');
  await app.press('id:task-toggle-1');
  await app.waitUntil(() => calls.some(c => c.op === 'attention_task' && c.done === true));
  await app.press('id:task-add-1');
  await app.waitUntil(() => app.texts().join("\n").includes("Fix the overview"));
  await app.press('id:task-link-1-thread-live');
  await app.waitUntil(() => calls.some(c => c.op === 'attention_task' && c.thread === 'thread-live' && c.unlink !== true));
  await app.waitUntil(() => app.texts().join("\n").includes("Unlink"));
  await app.press('id:task-unlink-1-thread-live');
  await app.waitUntil(() => calls.some(c => c.op === 'attention_task' && c.thread === 'thread-live' && c.unlink === true));
});

test("Navigator groups work by project and keeps Needs you in the attention layer", async () => {
  const { modules } = fixture({ multiWorkspace: true, attention: {
    requests: [{ id: "needs-1", kind: "decision", thread: "thread-fork", activity: "run-1", question: "Confirm the patch?", options: [] }],
  }});
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:home-screen");
  await app.waitFor("id:work-thread-thread-live");
  await app.waitFor("id:work-thread-thread-fork");
  expect(app.shows("id:project-group-demo")).toBe(true);
  expect(app.shows("id:project-group-other")).toBe(true);
  await app.waitFor("id:needs-request-needs-1");
  expect(app.texts("id:needs-section").join(" ")).toContain("Confirm the patch?");
  await app.type("id:work-filter", "Review");
  await app.waitUntil(() => !app.shows("id:work-thread-thread-live"));
  await app.waitFor("id:work-thread-thread-fork");
  await app.press("id:work-filter-clear");
  await app.waitFor("id:work-thread-thread-live");
  await app.press("id:project-toggle-demo");
  await app.waitUntil(() => !app.shows("id:work-thread-thread-live"));
  await app.press("id:project-toggle-demo");
  await app.waitFor("id:work-thread-thread-live");
  await app.press("id:needs-request-needs-1");
  await app.waitFor("id:attention-screen");
  await app.press("id:attention-return");
  await app.waitFor("id:home-screen");
  await app.press("id:nav-inbox");
  await app.waitFor("id:attention-screen");
  await app.press("id:attention-return");
  await app.waitFor("id:home-screen");
});

test('Inbox gates permission answers behind disclosure review and inspection returns to Inbox', async () => {
  const { calls, modules } = fixture({
    attention: {
      requests: [
        {
          id: 'req-perm',
          thread: 'thread-live',
          activity: 'act-agent',
          kind: 'permission',
          question: 'Run cargo test?',
          detail: '{\n  "command": ["cargo", "test"]\n}',
          options: [
            { id: 'allow-once', name: 'Allow once', kind: 'allow_once' },
            { id: 'allow-always', name: 'Allow always', kind: 'allow_always' },
            { id: 'reject-once', name: 'Reject once', kind: 'reject_once' },
          ],
        },
      ],
      activities: [
        {
          id: 'act-agent',
          thread: 'thread-live',
          kind: 'agent',
          title: 'Fix the overview',
          state: 'waiting',
          seq: 1,
          participant: 'main',
          edges: [],
        },
      ],
    },
  });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await app.waitFor("id:home-screen");
  await app.waitUntil(() => app.texts().join("\n").includes("Run cargo test?"));

  await app.press("id:nav-inbox");
  await app.waitFor("id:attention-screen");
  await app.waitFor("id:request-req-perm");
  const inboxTexts = app.texts().join("\n");
  expect(inboxTexts).toContain("Fix the overview");
  expect(inboxTexts).toContain("permission");
  expect(inboxTexts).toContain("Run cargo test?");
  expect(inboxTexts).not.toContain('"command"');
  expect(app.enabled("id:answer-req-perm-allow-once")).toBe(false);
  expect(app.enabled("id:answer-req-perm-allow-always")).toBe(false);
  expect(app.enabled("id:answer-req-perm-reject-once")).toBe(true);
  await expect(app.press("id:answer-req-perm-allow-once")).rejects.toMatchObject({
    code: "ERR_NSH_TEST_DISABLED",
  });
  expect(calls.some((call) => call.op === "attention_answer")).toBe(false);

  await app.press("id:request-open-req-perm");
  await app.waitFor("id:thread-detail");
  await app.waitFor("id:room-inspector");
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Peek");
  expect(app.texts().join("\n")).toContain("Fix the overview");
  await app.press("id:attention-return");
  await app.waitFor("id:attention-screen");
  await app.waitFor("id:request-req-perm");
  expect(calls.some((call) => call.op === "attention_answer")).toBe(false);

  await app.press("id:request-details-req-perm");
  await app.waitUntil(() => app.texts().join("\n").includes('"cargo"'));
  expect(app.texts().join("\n")).toContain("Hide details");
  expect(app.enabled("id:answer-req-perm-allow-once")).toBe(true);
  await app.press("id:answer-req-perm-allow-once");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        call.op === "attention_answer" &&
        call.request === "req-perm" &&
        call.option === "allow-once",
    ),
  );
  await app.waitFor("id:inbox-empty");
  expect(app.shows("id:request-req-perm")).toBe(false);
});

test("Interrupting a focused Room draft from Inbox returns to the same draft, selection and Focus", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("text:Fix the overview");
  await app.type("id:continue-prompt", "keep this draft");
  await app.press("id:turn-select-turn-1");
  await app.waitFor("id:selection-bar");
  await app.waitFor("text:1 Turn(s) · 1 Thread(s)");

  await app.press("id:room-focus-toggle");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  expect(app.shows("id:app-sidebar")).toBe(false);
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Focus");
  expect(app.texts().join("\n")).toContain("Exit Focus");
  expect(app.shows("id:selection-bar")).toBe(true);
  expect(app.shows("id:room-composer")).toBe(true);

  await app.keyboard.press("mod+shift+i");
  await app.waitFor("id:attention-screen");
  await app.waitFor("id:inbox-empty");
  await app.press("id:attention-return");
  await app.waitFor("id:thread-detail");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  expect(app.shows("id:app-sidebar")).toBe(false);
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Focus");
  expect(app.texts("id:selection-count").join(" ")).toContain("1 Turn(s) · 1 Thread(s)");
  expect(app.value("id:continue-prompt")).toBe("keep this draft");

  await app.press("id:room-focus-toggle");
  await app.waitFor("id:room-rail");
  await app.waitFor("id:app-sidebar");
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Live graph");
  await app.press("id:nav-home");
  await app.waitFor("id:home-screen");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:thread-detail");
  expect(app.value("id:continue-prompt")).toBe("keep this draft");

  await app.press("id:nav-home");
  await app.waitFor("id:home-screen");
  await app.press("id:home-recent-thread-fork");
  await app.waitFor("id:thread-detail");
  await app.waitUntil(() => app.texts().join("\n").includes("Review the patch"));
  expect(app.value("id:continue-prompt")).toBe("");
});

test("Focus mode hides rail and sidebar, Escape returns to Glance, and route changes clear Focus", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("id:room-rail");
  await app.waitFor("id:app-sidebar");
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Live graph");

  await app.press("id:room-focus-toggle");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  expect(app.shows("id:app-sidebar")).toBe(false);
  expect(app.shows("id:turn-list")).toBe(true);
  expect(app.shows("id:room-composer")).toBe(true);
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Focus");
  expect(app.texts().join("\n")).toContain("Exit Focus");

  await app.keyboard.press("escape");
  await app.waitFor("id:room-rail");
  await app.waitFor("id:app-sidebar");
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Live graph");

  await app.press("id:room-focus-toggle");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  await app.keyboard.press("mod+1");
  await app.waitFor("id:home-screen");
  await app.waitFor("id:app-sidebar");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:thread-detail");
  await app.waitFor("id:room-rail");
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Live graph");
});

test("Glance activity graph inspects parent and child calls, Version results and parallel forks", async () => {
  const { calls, modules } = fixture({
    attention: {
      activities: [
        {
          id: 'act-root',
          thread: 'thread-live',
          kind: 'agent',
          title: 'Plan patch',
          state: 'running',
          seq: 1,
          participant: 'main',
          detail: 'Planning the patch',
          version: HASH(2),
          edges: [{ kind: 'awaits', target: 'act-tool' }],
        },
        {
          id: 'act-tool',
          thread: 'thread-live',
          parent: 'act-root',
          kind: 'tool',
          title: 'Apply patch',
          state: 'completed',
          seq: 2,
          participant: 'main',
          edges: [],
        },
        {
          id: 'act-check',
          thread: 'thread-live',
          parent: 'act-tool',
          kind: 'check',
          title: 'Verify tests',
          state: 'failed',
          seq: 3,
          participant: 'main',
          edges: [],
        },
      ],
    },
  });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("id:activity-graph");
  await app.waitFor("id:activity-row-act-root");
  await app.waitFor("id:activity-row-act-tool");
  await app.waitFor("id:activity-show-resolved");
  expect(app.shows("id:activity-row-act-check")).toBe(false);
  await app.press("id:activity-show-resolved");
  await app.waitFor("id:activity-row-act-check");
  expect(app.shows("id:activity-graph-canvas")).toBe(true);
  expect(app.texts("id:room-mode-label").join(" ")).toContain("LIVE GRAPH");
  const glanceTexts = app.texts().join("\n");
  expect(glanceTexts).toContain("Plan patch");
  expect(glanceTexts).toContain("Apply patch");
  expect(glanceTexts).toContain("Verify tests");
  expect(app.shows("id:room-changes-toggle")).toBe(true);

  await app.press("id:activity-row-act-root");
  await app.waitFor("id:room-inspector");
  expect(app.texts("id:room-mode-label").join(" ")).toContain("PEEK");
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Peek");
  const rootTexts = app.texts().join("\n");
  expect(rootTexts).toContain("Plan patch");
  expect(rootTexts).toContain("Planning the patch");
  expect(rootTexts).toContain("root activity");
  expect(rootTexts).toContain("awaits");
  expect(rootTexts).toContain("act-tool");
  expect(app.shows("id:room-child-act-tool")).toBe(true);
  expect(app.shows("id:room-child-act-check")).toBe(true);
  await app.waitFor("id:room-result-version-20000000");
  const resultTexts = app.texts().join("\n");
  expect(resultTexts).toContain("Activity result");
  expect(resultTexts).toContain("Parallel fork");
  expect(resultTexts).toContain("Merge");
  expect(resultTexts).toContain("cherry-pick one turn");
  expect(app.shows("id:room-result-view-20000000")).toBe(true);

  await app.press("id:room-child-act-check");
  await app.waitUntil(() => app.texts().join("\n").includes("Verify tests"));
  const checkTexts = app.texts().join("\n");
  expect(checkTexts).toContain("failed");
  expect(checkTexts).toContain("child call");
  await app.waitFor("id:room-parent-link");
  expect(checkTexts).toContain("Apply patch");
  await app.waitFor("id:room-parallel-version-20000000");
  expect(app.texts().join("\n")).toContain("head unchanged");
  expect(app.shows("id:room-parallel-view-20000000")).toBe(true);

  await app.press("id:room-peek-back");
  await app.waitUntil(() => app.texts("id:room-inspector").join("\n").includes("Apply patch"));
  await app.press("id:room-peek-back");
  await app.waitUntil(() => app.texts("id:room-inspector").join("\n").includes("Plan patch"));
  await app.press("id:room-peek-back");
  await app.waitFor("id:room-glance");
  await app.waitFor("id:activity-graph");
  expect(app.texts("id:room-mode-label").join(" ")).toContain("LIVE GRAPH");

  await app.press("id:activity-row-act-root");
  await app.waitFor("id:room-result-view-20000000");
  await app.press("id:room-result-view-20000000");
  await app.waitFor("text:Viewing immutable Version 2000000000");
  await app.waitFor("text:Showing 1–1 of 1 Turn(s)");
  expect(app.texts().join("\n")).toContain("Inspect the patch");
  expect(app.texts().join("\n")).not.toContain("Run the tests");
  expect(
    calls.some(
      (call) => call.op === "thread_show" && call.thread === "thread-live" && call.version === HASH(2),
    ),
  ).toBe(true);

  await app.press("text:Back to head");
  await app.waitFor("text:Showing 1–2 of 2 Turn(s)");
  await app.waitUntil(() => app.texts().join("\n").includes("Run the tests"));

  await app.press("id:room-policy-quiet");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        call.op === "attention_policy" && call.thread === "thread-live" && call.policy === "quiet",
    ),
  );
  await app.press("id:room-policy-background");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        call.op === "attention_policy" &&
        call.thread === "thread-live" &&
        call.policy === "background",
    ),
  );
});

test("Terminal composer starts a consent-gated session and Inspect reads, inputs and stops it", async () => {
  const { calls, modules } = fixture({
    attention: {
      activities: [
        {
          id: 'act-agent',
          thread: 'thread-live',
          kind: 'agent',
          title: 'Agent work',
          state: 'running',
          seq: 1,
          participant: 'main',
          edges: [],
        },
        {
          id: 'term-child',
          thread: 'thread-live',
          parent: 'act-agent',
          kind: 'terminal',
          title: 'Child shell',
          state: 'running',
          seq: 2,
          participant: 'main',
          edges: [],
        },
      ],
    },
  });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("id:room-composer");
  expect(app.shows("id:working-toggle")).toBe(true);
  await app.press("id:room-mode-terminal");
  await app.waitFor("id:room-terminal-command");
  expect(app.texts().join("\n")).toContain("Terminal session");
  expect(app.value("id:continue-cwd")).toBe("/home/dev/demo/app");
  await app.type("id:room-terminal-command", "echo ready");

  await app.press("id:room-terminal-start");
  await app.waitFor("id:room-composer-error");
  expect(app.texts("id:room-composer-error").join(" ")).toContain("Execution requires explicit consent");
  expect(calls.some((call) => call.op === "terminal_start")).toBe(false);

  await app.press("id:continue-consent");
  await app.press("id:room-terminal-start");
  await app.waitUntil(() => calls.some((call) => call.op === "terminal_start"));
  const startCall = calls.find((call) => call.op === "terminal_start");
  expect(startCall).toEqual({
    op: "terminal_start",
    thread: "thread-live",
    cwd: "/home/dev/demo/app",
    command: ["echo", "ready"],
    consent: true,
  });
  await app.waitFor("id:activity-row-terminal-1");

  await app.press("id:activity-row-term-child");
  await app.waitFor("id:room-inspect-terminal");
  expect(app.texts().join("\n")).toContain(
    "Child terminal call — only root terminal activities owned by this Thread can be read, given input, or stopped.",
  );
  expect(app.shows("id:room-terminal-output")).toBe(false);
  expect(app.shows("id:room-terminal-input")).toBe(false);
  expect(app.shows("id:room-terminal-stop")).toBe(false);
  await app.press("id:room-peek-close");
  await app.waitFor("id:room-glance");

  await app.press("id:activity-row-terminal-1");
  await app.waitFor("id:room-inspect-terminal");
  await app.waitFor("id:room-terminal-output");
  await app.waitUntil(() => app.texts("id:room-terminal-output").join("\n").includes("$ echo ready"));
  expect(calls.some((call) => call.op === "terminal_read" && call.id === "terminal-1")).toBe(true);

  await app.type("id:room-terminal-input", "hello");
  await app.press("id:room-terminal-send");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        call.op === "terminal_input" &&
        call.id === "terminal-1" &&
        call.text === "hello" &&
        call.consent === true,
    ),
  );
  await app.waitUntil(() => app.texts("id:room-terminal-output").join("\n").includes("> hello"));
  expect(app.value("id:room-terminal-input")).toBe("");

  await app.type("id:room-terminal-input", "next");
  await app.submit("id:room-terminal-input");
  await app.waitUntil(() =>
    calls.some(
      (call) =>
        call.op === "terminal_input" &&
        call.id === "terminal-1" &&
        call.text === "next\n" &&
        call.consent === true,
    ),
  );

  await app.press("id:room-terminal-stop");
  await app.waitUntil(() => calls.some((call) => call.op === "terminal_stop" && call.id === "terminal-1"));
  await app.waitFor("text:Terminal session ended.");
  expect(app.shows("id:room-terminal-stop")).toBe(false);
  expect(app.shows("id:room-terminal-input")).toBe(false);
});


test("Git is read on demand and scoped to the selected Thread's local Run", async () => {
  const { calls, modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 900, modules });
  await openThreadRoom(app);
  await app.waitFor("id:room-changes-toggle");
  expect(calls.some(c => c.op === "attention_changes")).toBe(false);
  await app.press("id:room-changes-toggle");
  await app.waitFor("id:room-changes-branch");
  expect(app.texts("id:room-changes-branch").join(' ')).toContain('feature/search');
  const query = calls.find(c => c.op === "attention_changes");
  expect(query?.thread).toBe("thread-live");
  expect(typeof query?.run_id).toBe("string");
  expect(query?.cwd).toBe(undefined);
  await app.press("id:room-changes-diff-open");
  await app.waitFor("id:room-changes-unstaged-diff");
});

test("Review handoff previews selected pinned turns and never continues the target session", async () => {
  const {calls,modules} = fixture();
  const app = await open("./App.tsx",{width:1320,height:960,modules});
  await openThreadRoom(app,"thread-fork");
  await app.press("id:turn-select-turn-file");
  await app.press("id:thread-back");
  await app.waitFor("id:home-screen");
  await app.press("id:home-thread-thread-live");
  await app.waitFor("id:room-reference-preview");
  await app.press("id:focus-run-settings");
  await app.type("id:continue-command", "codex-acp --stdio");
  await app.type("id:continue-prompt", "review this");
  await app.press("id:continue-consent");
  await app.press("id:room-reference-preview");
  await app.waitFor("id:room-reference-preview-text");
  await app.press("id:continue-plan");
  expect(calls.some(c => c.op === "thread_continue_plan")).toBe(false);
  await app.press("id:room-reference-confirm");
  await app.press("id:continue-plan");
  await app.waitUntil(() => calls.some(c => c.op === "thread_continue_plan"));
  const plan=calls.find(c=>c.op === "thread_continue_plan");
  expect(plan?.references).toEqual(["thread/thread-fork@"+HASH(3)+"/turn-file"]);
  expect(plan?.reference_digest).toBe("a".repeat(64));
  expect(plan?.fresh).toBe(true);
  expect(plan?.turns).toBe(undefined);
});


test("A task follows explicitly linked work and returns from Inspect without taking unrelated results", async () => {
  const {modules, calls} = fixture({attention:{activities:[
    { id:'linked',thread:'thread-live',seq:1,title:'Check scope',state:'completed',kind:'check',detail:'Tests passed' },
    { id:'other',thread:'thread-fork',seq:2,title:'Unrelated output',state:'completed',kind:'terminal' },
  ]}});
  const app=await open("./App.tsx",{width:1260,height:850,modules});
  await app.waitFor("id:home-screen");
  await app.press("id:nav-tasks");
  await app.type("id:task-title", "Scope fix");
  await app.press("id:task-create");
  await app.waitFor("id:task-add-1");
  await app.press("id:task-add-1");
  await app.waitFor("id:task-link-1-thread-live");
  await app.press("id:task-link-1-thread-live");
  await app.waitFor("id:task-thread-1-thread-live");
  await app.press("id:task-open-1");
  await app.waitFor("id:task-activity-linked");
  expect(app.shows("id:task-activity-other")).toBe(false);
  expect(calls.some(c => c.op === "attention_task_activity" && c.id === "1")).toBe(true);
  await app.press("id:task-inspect-linked");
  await app.waitFor("id:room-inspector");
  await app.press("id:attention-return");
  await app.waitFor("id:task-detail-1");
});


test("Terminal history selects a pinned command without starting a session", async () => {
  const {modules,calls} = fixture();
  const app = await open("./App.tsx", {width:1260,height:880,modules});
  await app.waitFor("id:nav-terminal");
  await app.press("id:nav-terminal");
  await app.waitFor("id:terminal-hit-turn-file");
  await app.press("id:terminal-select-turn-file");
  await app.waitFor("id:terminal-history-selection");
  expect(calls.some(c => c.op === "thread_search" && c.source_kind === "terminal")).toBe(true);
  expect(calls.some(c => c.op === "terminal_start" || c.op === "thread_continue_stream_start")).toBe(false);
  await app.press("id:terminal-send-current");
  await app.waitFor("id:thread-detail");
  await app.waitFor("id:room-reference-preview");
  await app.press("id:nav-inbox");
  await app.waitFor("id:attention-return");
  await app.press("id:attention-return");
  await app.waitFor("id:room-reference-preview");
  expect(app.shows("id:room-seed-info")).toBe(false);
  await app.press("id:room-reference-preview");
  await app.waitFor("id:room-reference-confirm");
  expect(calls.some(c => c.op === "attention_preview")).toBe(true);
  expect(calls.some(c => c.op === "terminal_start" || c.op === "thread_continue_stream_start")).toBe(false);
});


test("700x600 keeps the conversation and Send visible with execution settings open", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", {width:700, height:600, modules});
  await openThreadRoom(app);
  const checkRoom = () => {
    const timeline = app.layout("id:thread-timeline");
    const send = app.layout("id:continue-stream-start");
    expect(timeline?.height ?? 0).toBeGreaterThan(48);
    expect(send?.height ?? 0).toBeGreaterThan(16);
    expect((send?.y ?? 600) + (send?.height ?? 0)).toBeLessThanOrEqual(600);
  };
  await app.waitFor("id:continue-stream-start");
  checkRoom();
  await app.press("id:focus-run-settings");
  await app.waitFor("id:room-settings-scroll");
  checkRoom();
  await app.press("id:room-focus-toggle");
  await app.press("id:focus-run-settings");
  await app.waitFor("id:room-settings-scroll");
  checkRoom();
  await app.press("id:room-focus-toggle");
  await app.press("id:room-rail-toggle");
  await app.waitFor("id:room-rail");
  expect(app.layout("id:room-rail")?.width ?? 0).toBeGreaterThan(650);
});

test("Nested interruptions restore each visit to the same Thread independently", async () => {
  const { modules } = fixture({ manyTurns: true, attention: {
    activities: [{ id: 'check-1', kind: 'check', title: 'Verify', state: 'failed', thread: 'thread-live', seq: 1 }],
    requests: [{ id: 'review-1', kind: 'failure', question: 'Verify failed', thread: 'thread-live', activity: 'check-1', options: [] }],
  }});
  const app = await open('./App.tsx', { width: 1280, height: 900, modules });
  await openThreadRoom(app);
  await app.press('id:turn-page-next');
  await app.waitUntil(() => app.texts('id:turn-page-info').join(' ').includes('2 of'));
  await app.press('id:nav-inbox');
  await app.waitFor('id:request-open-review-1');
  await app.press('id:request-open-review-1');
  await app.waitFor('id:turn-page-prev');
  await app.press('id:turn-page-prev');
  await app.waitUntil(() => app.texts('id:turn-page-info').join(' ').includes('1 of'));
  await app.press('id:attention-return');
  await app.waitFor('id:attention-screen');
  await app.press('id:attention-return');
  await app.waitUntil(() => app.texts('id:turn-page-info').join(' ').includes('2 of'));
});


test("Attention Shell keeps one conversation mainline and one unified live graph of agents, terminals and tools", async () => {
  const { modules } = fixture({ attention: { activities: [
    { id: "act-root", thread: "thread-live", kind: "agent", title: "Plan patch", state: "running", seq: 1, participant: "main", detail: "Planning the patch", edges: [] },
    { id: "act-tool", thread: "thread-live", parent: "act-root", kind: "tool", title: "Apply patch", state: "running", seq: 2, participant: "main", edges: [] },
    { id: "terminal-1", thread: "thread-live", kind: "terminal", title: "cargo test", state: "running", seq: 3, participant: "main", edges: [] },
  ] } });
  const app = await open("./App.tsx", { width: 1280, height: 860, modules });
  await openThreadRoom(app);
  expect(app.shows("id:surface-tabs")).toBe(false);
  expect(app.shows("id:surface-focus")).toBe(false);
  expect(app.shows("id:continue-command")).toBe(false);
  expect(app.shows("id:run-banner")).toBe(false);
  await app.type("id:continue-prompt", "keep this draft");

  // The live graph unifies agents, tool calls and terminals; selecting a node only Peeks.
  await app.waitFor("id:activity-row-act-root");
  await app.waitFor("id:activity-row-act-tool");
  await app.waitFor("id:activity-row-terminal-1");
  await app.press("id:activity-row-act-root");
  await app.waitFor("id:room-inspector");
  await app.waitFor("id:room-peek-promote");
  expect(app.texts("id:room-mode-label").join(" ")).toContain("PEEK");
  expect(app.value("id:continue-prompt")).toBe("keep this draft");

  // Inline delegation is another scale of the same graph: it also Peeks instead of replacing main.
  await app.press("id:delegation-act-root");
  await app.waitFor("id:room-inspector");
  expect(app.shows("id:continue-prompt")).toBe(true);

  await app.press("id:room-peek-promote");
  await app.waitFor("id:activity-surface");
  await app.waitFor("id:surface-focus");
  expect(app.texts("id:surface-focus-title").join(" ")).toContain("Plan patch");
  await app.press("id:surface-back");
  await app.waitFor("id:continue-prompt");
  await app.waitFor("id:thread-timeline");
  expect(app.value("id:continue-prompt")).toBe("keep this draft");

  // Terminal is a node in the graph, not a peer tab competing with Conversation.
  await app.press("id:activity-row-terminal-1");
  await app.waitFor("id:room-inspect-terminal");
  await app.waitFor("id:room-peek-promote");
  await app.press("id:room-peek-promote");
  await app.waitFor("id:terminal-surface");
  await app.waitFor("id:room-terminal-output");
  expect(app.shows("id:room-composer")).toBe(false);
  await app.press("id:surface-back");
  await app.waitFor("id:continue-prompt");

  // Expanded graph is the third scale; selecting a node still Peeks beside it.
  await app.press("id:room-graph-expand");
  await app.waitFor("id:live-graph-surface");
  await app.waitFor("id:activity-row-terminal-1");
  await app.press("id:activity-row-terminal-1 >> nth=0");
  await app.waitFor("id:room-inspector");
  await app.press("id:surface-back");
  await app.waitFor("id:continue-prompt");

  // Changes is opened from the side summary into focused work, then returned from.
  await app.waitFor("id:room-changes-toggle");
  await app.press("id:room-changes-toggle");
  await app.waitFor("id:room-changes-open");
  await app.press("id:room-changes-open");
  await app.waitFor("id:surface-changes");
  await app.waitFor("id:surface-changes-branch");
  expect(app.texts("id:surface-changes-branch").join(" ")).toContain("feature/search");
  await app.press("id:surface-back");
  await app.waitFor("id:continue-prompt");

  await app.press("id:room-rail-toggle");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  await app.press("id:room-rail-toggle");
  await app.waitFor("id:room-rail");
  await app.press("id:focus-run-settings");
  await app.waitFor("id:room-settings-scroll");
  await app.waitFor("id:continue-command");
});

test("Connect agent discovers installed agents and configures a real local ACP profile", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 860, modules });
  await openThreadRoom(app);
  await app.waitFor("id:room-config-summary");
  expect(app.texts("id:room-config-summary").join(" ")).toContain("No agent connected");
  expect(app.shows("id:agent-connect-open")).toBe(true);

  await app.press("id:agent-connect-open");
  await app.waitFor("id:agent-connect-modal");
  await app.waitFor("id:agent-card-claude");
  const modalTexts = app.texts("id:agent-connect-modal").join("\n");
  expect(modalTexts).toContain("Claude Code");
  expect(modalTexts).toContain("Ready");
  expect(modalTexts).toContain("Signed in");
  expect(modalTexts).toContain("OpenCode");
  expect(modalTexts).toContain("Sign in first");
  expect(modalTexts).toContain("Cursor Agent");
  expect(modalTexts).toContain("Not installed");
  expect(app.texts("id:agent-command-claude").join(" ")).toBe(
    "bunx @agentclientprotocol/claude-agent-acp",
  );

  await app.press("id:connect-agent-claude");
  await app.waitUntil(() => !app.shows("id:agent-connect-modal"));
  await app.waitUntil(() =>
    app.texts("id:room-config-summary").join(" ").includes("Claude Code"),
  );

  await app.press("id:focus-run-settings");
  await app.waitFor("id:room-settings-scroll");
  await app.waitFor("id:continue-command");
  expect(app.value("id:continue-command")).toBe(
    "bunx @agentclientprotocol/claude-agent-acp",
  );
  expect(app.value("id:continue-provider")).toBe("claude");
  expect(app.value("id:continue-cwd")).toBe("/home/dev/demo/app");
  expect(app.texts().join("\n")).toContain("Claude Code · claude");
  expect(app.shows("id:agent-connect-open")).toBe(true);
  expect(app.texts("id:agent-connect-open").join(" ")).toContain("Change agent");
});

test("Switching Threads from History resets a promoted Surface and opens Conversation", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.waitFor("id:room-changes-toggle");
  await app.press("id:room-changes-toggle");
  await app.waitFor("id:room-changes-open");
  await app.press("id:room-changes-open");
  await app.waitFor("id:surface-changes");

  await app.press("id:nav-threads");
  await app.waitFor("id:thread-list");
  await app.press("id:thread-row-thread-fork");
  await app.waitFor("id:thread-detail");
  await app.waitFor("id:continue-prompt");
  expect(app.shows("id:surface-focus")).toBe(false);
  expect(app.shows("id:surface-changes")).toBe(false);
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Live graph");
});

test("Narrow navigation uses interrupt for Inbox and exposes Tasks, Terminal, Replica and Search", async () => {
  const { modules } = fixture();
  const app = await open("./App.tsx", { width: 700, height: 780, modules });
  await openThreadRoom(app);
  await app.waitFor("id:continue-prompt");
  await app.type("id:continue-prompt", "narrow draft");
  expect(app.shows("id:mobile-nav-tasks")).toBe(true);
  expect(app.shows("id:mobile-nav-terminal")).toBe(true);
  expect(app.shows("id:mobile-nav-replica")).toBe(true);
  expect(app.shows("id:mobile-nav-palette")).toBe(true);

  await app.press("id:mobile-nav-inbox");
  await app.waitFor("id:attention-screen");
  await app.press("id:attention-return");
  await app.waitFor("id:thread-detail");
  await app.waitFor("id:continue-prompt");
  expect(app.value("id:continue-prompt")).toBe("narrow draft");

  await app.press("id:mobile-nav-palette");
  await app.waitFor("id:palette-item-goto-replica");
  await app.keyboard.press("escape");
});

test("Narrow Live graph opens as an overlay, closes, and yields to a promoted Surface", async () => {
  const { modules } = fixture({
    attention: {
      activities: [
        { id: "act-root", thread: "thread-live", kind: "agent", title: "Plan patch", state: "running", seq: 1, participant: "main", edges: [] },
        { id: "terminal-1", thread: "thread-live", kind: "terminal", title: "cargo test", state: "running", seq: 2, participant: "main", edges: [] },
      ],
    },
  });
  const app = await open("./App.tsx", { width: 700, height: 780, modules });
  await openThreadRoom(app);
  expect(app.shows("id:room-rail")).toBe(false);

  await app.press("id:room-rail-toggle");
  await app.waitFor("id:room-rail");
  await app.press("id:room-rail-toggle");
  await app.waitUntil(() => !app.shows("id:room-rail"));

  await app.press("id:room-rail-toggle");
  await app.waitFor("id:room-rail");
  await app.press("id:room-graph-expand");
  await app.waitFor("id:live-graph-surface");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  expect(app.texts("id:surface-focus-title").join(" ")).toContain("Live graph");
  await app.press("id:surface-back");
  await app.waitFor("id:continue-prompt");
  expect(app.shows("id:room-rail")).toBe(false);

  await app.press("id:room-rail-toggle");
  await app.waitFor("id:room-rail");
  await app.waitFor("id:room-changes-toggle");
  await app.press("id:room-changes-toggle");
  await app.waitFor("id:room-changes-open");
  await app.press("id:room-changes-open");
  await app.waitFor("id:surface-changes");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  await app.press("id:surface-back");
  await app.waitFor("id:continue-prompt");
});

test("Peek exits Focus and Focus execution settings keep Fresh and Plan visible", async () => {
  const { modules } = fixture({
    attention: {
      activities: [
        { id: "act-root", thread: "thread-live", kind: "agent", title: "Plan patch", state: "running", seq: 1, participant: "main", edges: [] },
      ],
    },
  });
  const app = await open("./App.tsx", { width: 1280, height: 820, modules });
  await openThreadRoom(app);
  await app.press("id:room-focus-toggle");
  await app.waitUntil(() => !app.shows("id:room-rail"));
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Focus");

  await app.press("id:focus-run-settings");
  await app.waitFor("id:room-settings-scroll");
  await app.waitFor("id:continue-plan");
  expect(app.shows("id:room-fresh")).toBe(true);
  expect(app.shows("id:continue-plan")).toBe(true);

  await app.press("id:focus-run-settings");
  await app.press("id:delegation-act-root");
  await app.waitFor("id:room-inspector");
  await app.waitFor("id:room-rail");
  expect(app.texts("id:room-mode-badge").join(" ")).toContain("Peek");
  expect(app.texts("id:room-mode-badge").join(" ")).not.toContain("Focus");
  expect(app.texts("id:room-focus-toggle").join(" ")).toContain("Focus");
  expect(app.texts("id:room-focus-toggle").join(" ")).not.toContain("Exit Focus");
});
