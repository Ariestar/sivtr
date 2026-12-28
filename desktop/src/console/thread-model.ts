/** Pure presentation helpers for the Thread model desktop workspace. */
import type { ThreadVersion, Turn, TurnItem, TurnProvenance } from "../lib/thread";

export const THREAD_PAGE_SIZE = 25;
export const TURN_PAGE_SIZE = 20;

export function shortHash(value: string | null | undefined, length = 8): string {
  if (!value) return "—";
  return value.length > length ? value.slice(0, length) : value;
}

export function turnNumber(turn: Turn, pageIndex: number, pageOffset = 0): number {
  if (typeof turn.number === "number" && Number.isFinite(turn.number)) {
    return turn.number;
  }
  if (typeof turn.position === "number" && Number.isFinite(turn.position)) {
    return turn.position;
  }
  return pageOffset + pageIndex + 1;
}

export function turnNumberLabel(turn: Turn, pageIndex: number, pageOffset = 0): string {
  return `#${turnNumber(turn, pageIndex, pageOffset)}`;
}

export function turnPreview(turn: Turn, limit = 140): string {
  for (const segment of turnSegments(turn)) {
    const text =
      segment.kind === "message"
        ? segment.text
        : segment.kind === "action"
          ? segment.input || segment.output || segment.target
          : segment.name;
    const compact = text.replace(/\s+/g, " ").trim();
    if (!compact) continue;
    return compact.length > limit ? `${compact.slice(0, limit - 1)}…` : compact;
  }
  return shortHash(turn.turn_id, 8);
}

export function splitCommandLine(input: string): string[] {
  const result: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  let started = false;
  const chars = [...input];
  for (let index = 0; index < chars.length; index += 1) {
    const char = chars[index];
    if (quote === "'") {
      if (char === "'") quote = null;
      else current += char;
      continue;
    }
    if (char === "\\") {
      const next = chars[index + 1];
      // Inside double quotes only `\"` and `\\` escape; other backslashes stay literal
      // so Windows paths such as "C:\repo" survive. Outside quotes, shell-style
      // escapes cover whitespace, quotes and backslash; ordinary backslashes stay.
      const escapable = quote
        ? next === '"' || next === "\\"
        : next !== undefined &&
          (/\s/.test(next) || next === '"' || next === "'" || next === "\\");
      if (escapable) {
        current += next;
        index += 1;
      } else {
        current += char;
      }
      started = true;
      continue;
    }
    if (quote === '"') {
      if (char === '"') quote = null;
      else current += char;
      continue;
    }
    if (char === '"' || char === "'") {
      quote = char;
      started = true;
      continue;
    }
    if (/\s/.test(char)) {
      if (started) {
        result.push(current);
        current = "";
        started = false;
      }
      continue;
    }
    current += char;
    started = true;
  }
  if (started) result.push(current);
  return result;
}

export function acpUpdateText(update: unknown): string {
  if (!update || typeof update !== "object") return "";
  const record = update as Record<string, unknown>;
  const params =
    record.params && typeof record.params === "object"
      ? (record.params as Record<string, unknown>)
      : record;
  const candidate =
    params.update && typeof params.update === "object"
      ? (params.update as Record<string, unknown>)
      : params;
  const kind = typeof candidate.sessionUpdate === "string" ? candidate.sessionUpdate : "";
  if (kind && !kind.includes("chunk") && !kind.includes("message") && !kind.includes("thought")) {
    return "";
  }
  const content = candidate.content ?? candidate;
  if (typeof content === "string") return content;
  if (content && typeof content === "object") {
    const object = content as Record<string, unknown>;
    if (typeof object.text === "string") return object.text;
    if (typeof object.content === "string") return object.content;
  }
  return "";
}

export function provenanceLine(provenance: TurnProvenance | undefined): string {
  if (!provenance) return "Unknown provenance";
  const pieces: string[] = [];
  pieces.push(provenance.provider || provenance.source_kind || "local");
  if (provenance.source_kind && provenance.provider && provenance.source_kind !== provenance.provider) {
    pieces.push(provenance.source_kind);
  }
  if (provenance.model) pieces.push(provenance.model);
  const at = provenance.ended_at || provenance.started_at;
  if (at) pieces.push(at.slice(0, 16).replace("T", " "));
  if (provenance.event_start !== null && provenance.event_start !== undefined) {
    const end = provenance.event_end;
    pieces.push(
      end !== null && end !== undefined && end !== provenance.event_start
        ? `events ${provenance.event_start}-${end}`
        : `event ${provenance.event_start}`,
    );
  }
  return pieces.join(" · ");
}

export function formatTime(value: string | null | undefined): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString("en-GB", {
    month: "short",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export type TurnSegment =
  | {
      key: string;
      kind: "message";
      role: string;
      label?: string;
      text: string;
    }
  | {
      key: string;
      kind: "action";
      actor?: string;
      target: string;
      input?: string;
      output?: string;
      status?: string;
    }
  | {
      key: string;
      kind: "attachment";
      name: string;
      mediaType: string;
      hash: string;
      bytes?: number;
    };

function extractText(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (Array.isArray(value)) return value.map(extractText).filter(Boolean).join("\n");
  if (typeof value === "object") {
    const record = value as Record<string, unknown>;
    if (typeof record.content === "string") return record.content;
    if (record.content !== undefined) return extractText(record.content);
    if (typeof record.text === "string") return record.text;
    if (typeof record.Text === "string") return record.Text;
    if (record.Text && typeof record.Text === "object") {
      const inner = record.Text as Record<string, unknown>;
      if (typeof inner.content === "string") return inner.content;
      return extractText(inner);
    }
    try {
      return JSON.stringify(value);
    } catch {
      return String(value);
    }
  }
  return String(value);
}

function targetLabel(target: unknown): string {
  if (typeof target === "string") return target;
  if (!target || typeof target !== "object") return "action";
  const record = target as Record<string, unknown>;
  if ("Shell" in record) return "shell";
  if (record.Tool && typeof record.Tool === "object") {
    const name = (record.Tool as Record<string, unknown>).name;
    if (typeof name === "string" && name) return `tool: ${name}`;
  }
  if (record.Mcp && typeof record.Mcp === "object") {
    const mcp = record.Mcp as Record<string, unknown>;
    return `mcp: ${String(mcp.server ?? "")}/${String(mcp.tool ?? "")}`;
  }
  if (record.Agent && typeof record.Agent === "object") {
    const name = (record.Agent as Record<string, unknown>).name;
    if (typeof name === "string" && name) return `agent: ${name}`;
  }
  if (typeof record.name === "string") return `tool: ${record.name}`;
  return "action";
}

function recordSegments(value: Record<string, unknown>, keyPrefix: string): TurnSegment[] {
  const segments: TurnSegment[] = [];
  const parts = Array.isArray(value.parts) ? value.parts : [];
  parts.forEach((partValue, index) => {
    if (!partValue || typeof partValue !== "object") return;
    const part = partValue as Record<string, unknown>;
    const kind = typeof part.kind === "string" ? part.kind : "";
    if (kind === "message") {
      const role = typeof part.role === "string" ? part.role : "message";
      const text = extractText(part.content);
      if (text || role) {
        segments.push({
          key: `${keyPrefix}-part-${index}`,
          kind: "message",
          role,
          label: typeof part.label === "string" ? part.label : undefined,
          text,
        });
      }
      return;
    }
    if (kind === "action") {
      const output = part.output !== undefined ? extractText(part.output) : "";
      segments.push({
        key: `${keyPrefix}-part-${index}`,
        kind: "action",
        actor: typeof part.actor === "string" ? part.actor : undefined,
        target: targetLabel(part.target),
        input: part.input !== undefined ? extractText(part.input) : undefined,
        output: output || undefined,
        status: typeof part.status === "string" ? part.status : undefined,
      });
      return;
    }
    const text = extractText(part);
    if (text) {
      segments.push({
        key: `${keyPrefix}-part-${index}`,
        kind: "message",
        role: "system",
        text,
      });
    }
  });
  if (segments.length === 0) {
    const text = extractText(value);
    if (text) {
      segments.push({
        key: `${keyPrefix}-raw`,
        kind: "message",
        role: "system",
        text,
      });
    }
  }
  return segments;
}

function eventSegments(value: Record<string, unknown>, keyPrefix: string): TurnSegment[] {
  const kind = typeof value.kind === "string" ? value.kind : "";
  if (kind === "message") {
    return [
      {
        key: `${keyPrefix}-msg`,
        kind: "message",
        role: typeof value.role === "string" ? value.role : "message",
        text: typeof value.text === "string" ? value.text : extractText(value.text),
      },
    ];
  }
  if (kind === "tool_call") {
    return [
      {
        key: `${keyPrefix}-tool`,
        kind: "action",
        actor: "agent",
        target: `tool: ${typeof value.name === "string" ? value.name : "tool"}`,
        input: value.input !== undefined ? extractText(value.input) : undefined,
        status: typeof value.status === "string" ? value.status : undefined,
      },
    ];
  }
  if (kind === "tool_update") {
    const output = value.output !== undefined ? extractText(value.output) : "";
    return [
      {
        key: `${keyPrefix}-tool-update`,
        kind: "action",
        actor: "agent",
        target: `tool: ${typeof value.call_id === "string" ? value.call_id : "update"}`,
        output: output || undefined,
        status: typeof value.status === "string" ? value.status : undefined,
      },
    ];
  }
  if (kind === "attachment") {
    return [
      {
        key: `${keyPrefix}-attachment`,
        kind: "attachment",
        name: typeof value.name === "string" && value.name ? value.name : "attachment",
        mediaType:
          typeof value.media_type === "string" ? value.media_type : "application/octet-stream",
        hash: typeof value.hash === "string" ? value.hash : "",
        bytes: typeof value.bytes === "number" ? value.bytes : undefined,
      },
    ];
  }
  const text = extractText(value);
  return text
    ? [
        {
          key: `${keyPrefix}-${kind || "event"}`,
          kind: "message",
          role: "system",
          label: kind || undefined,
          text,
        },
      ]
    : [];
}

export function turnSegments(turn: Turn): TurnSegment[] {
  const segments: TurnSegment[] = [];
  const items: TurnItem[] = turn.items ?? [];
  items.forEach((item, index) => {
    const value = item.value;
    if (!value || typeof value !== "object") {
      const text = extractText(value);
      if (text) {
        segments.push({
          key: `${turn.turn_id}-${index}`,
          kind: "message",
          role: "system",
          text,
        });
      }
      return;
    }
    const record = value as Record<string, unknown>;
    if (item.kind === "record" || Array.isArray(record.parts)) {
      segments.push(...recordSegments(record, `${turn.turn_id}-${index}`));
    } else {
      segments.push(...eventSegments(record, `${turn.turn_id}-${index}`));
    }
  });
  if (segments.length === 0 && turn.body.length > 0) {
    segments.push({
      key: `${turn.turn_id}-placeholder`,
      kind: "message",
      role: "system",
      text: `${turn.body.length} body item(s)`,
    });
  }
  return segments;
}

export function attachmentCount(turn: Turn): number {
  return turnSegments(turn).filter((segment) => segment.kind === "attachment").length;
}

export function toolCount(turn: Turn): number {
  return turnSegments(turn).filter((segment) => segment.kind === "action").length;
}

type ActionCategory = "command" | "edit" | "read" | "search" | "mcp" | "agent" | "tool";

function actionCategory(target: string): ActionCategory {
  const normalized = target.trim().toLowerCase();
  if (normalized.startsWith("mcp:")) return "mcp";
  if (normalized.startsWith("agent:")) return "agent";
  const name = normalized.replace(/^tool:\s*/, "");
  if (
    normalized === "shell" ||
    /(^|[^a-z])(bash|shell|exec|terminal|command|run|cmd)([^a-z]|$)/.test(name)
  ) {
    return "command";
  }
  if (/(^|[^a-z])(edit|write|patch|apply|create|delete|remove|move|rename)([^a-z]|$)/.test(name)) {
    return "edit";
  }
  if (/(^|[^a-z])(read|cat|view|open|inspect)([^a-z]|$)/.test(name)) {
    return "read";
  }
  if (/(^|[^a-z])(grep|glob|search|find|query)([^a-z]|$)/.test(name)) {
    return "search";
  }
  return "tool";
}

const ACTION_SUMMARY_ORDER: ActionCategory[] = [
  "command",
  "edit",
  "read",
  "search",
  "mcp",
  "agent",
  "tool",
];

function actionSummaryPhrase(category: ActionCategory, count: number): string {
  switch (category) {
    case "command":
      return count === 1 ? "Ran 1 command" : `Ran ${count} commands`;
    case "edit":
      return count === 1 ? "Edited 1 file" : `Edited ${count} files`;
    case "read":
      return count === 1 ? "Read 1 file" : `Read ${count} files`;
    case "search":
      return count === 1 ? "Searched once" : `Searched ${count} times`;
    case "mcp":
      return count === 1 ? "Called 1 MCP tool" : `Called ${count} MCP tools`;
    case "agent":
      return count === 1 ? "Delegated 1 agent" : `Delegated ${count} agents`;
    default:
      return count === 1 ? "Used 1 tool" : `Used ${count} tools`;
  }
}

/** T3-style one-line activity summary: commands, edits, reads, searches, MCP and agents. */
export function actionSummary(segments: TurnSegment[]): string {
  const actions = segments.filter(
    (segment): segment is Extract<TurnSegment, { kind: "action" }> => segment.kind === "action",
  );
  if (actions.length === 0) return "No activity";
  const counts = new Map<ActionCategory, number>();
  let failed = 0;
  for (const action of actions) {
    const category = actionCategory(action.target);
    counts.set(category, (counts.get(category) ?? 0) + 1);
    if ((action.status ?? "").toLowerCase() === "failed") failed += 1;
  }
  const parts = ACTION_SUMMARY_ORDER.flatMap((category) => {
    const count = counts.get(category) ?? 0;
    return count > 0 ? [actionSummaryPhrase(category, count)] : [];
  });
  if (failed > 0) parts.push(failed === 1 ? "1 failed" : `${failed} failed`);
  return parts.join(" · ");
}

export function versionParentsText(parents: string[]): string {
  if (parents.length === 0) return "root version";
  if (parents.length === 1) return `parent ${shortHash(parents[0])}`;
  return `${parents.length} parents · ${parents.map((parent) => shortHash(parent, 6)).join(" + ")}`;
}

export function versionRelationLabel(relation: string): string {
  switch (relation) {
    case "initial":
      return "Initial";
    case "import":
      return "Imported";
    case "append":
      return "Append";
    case "merge":
      return "Merge";
    case "compose":
      return "Compose";
    case "edit":
      return "Edit";
    case "exclude":
      return "Exclude";
    case "reorder":
      return "Reorder";
    case "restore":
      return "Restore";
    case "split":
      return "Split";
    case "fork":
      return "Fork";
    default:
      return relation || "Version";
  }
}

export type VersionGraphEdge = { from: number; to: number };

export type VersionGraphRow = {
  version: ThreadVersion;
  lane: number;
  laneCount: number;
  /** Full-height vertical lanes passing through this row. */
  through: number[];
  /** Half-height lanes above the node center. */
  top: number[];
  /** Half-height lanes below the node center. */
  bottom: number[];
  /** Horizontal merge edges at the node center. */
  edges: VersionGraphEdge[];
};

/**
 * Lay out a newest-first Version list as a git-style lane graph. Parent edges
 * point downward; merges open a second lane and reconnect at the parent row.
 */
export function buildVersionGraph(versions: ThreadVersion[]): {
  rows: VersionGraphRow[];
  laneCount: number;
} {
  const active: Array<string | null> = [];
  const rows: Omit<VersionGraphRow, "laneCount">[] = [];

  for (const version of versions) {
    const before = [...active];
    let lane = before.indexOf(version.id);
    if (lane === -1) {
      const free = before.findIndex((id) => id === null);
      if (free >= 0) {
        lane = free;
      } else {
        lane = before.length;
        active.push(null);
      }
    }
    while (active.length <= lane) active.push(null);
    active[lane] = null;

    const outgoing: number[] = [];
    const edges: VersionGraphEdge[] = [];
    for (const parent of version.parents ?? []) {
      if (!parent || parent === version.id) continue;
      let parentLane = active.findIndex((id) => id === parent);
      if (parentLane === -1) {
        if (outgoing.length === 0 && active[lane] === null) {
          parentLane = lane;
        } else {
          const free = active.findIndex((id) => id === null);
          if (free >= 0) {
            parentLane = free;
          } else {
            parentLane = active.length;
            active.push(null);
          }
        }
        active[parentLane] = parent;
      }
      outgoing.push(parentLane);
      if (parentLane !== lane) edges.push({ from: lane, to: parentLane });
    }

    const after = [...active];
    const top = new Set<number>();
    const bottom = new Set<number>();
    const through = new Set<number>();
    if (before[lane] === version.id) top.add(lane);
    for (const parentLane of outgoing) bottom.add(parentLane);
    const maxLanes = Math.max(before.length, after.length);
    for (let index = 0; index < maxLanes; index += 1) {
      if (index === lane) continue;
      const had = before[index] ?? null;
      const has = after[index] ?? null;
      if (had !== null && has !== null) through.add(index);
      else if (had !== null) top.add(index);
      else if (has !== null && !bottom.has(index)) bottom.add(index);
    }
    rows.push({
      version,
      lane,
      through: [...through].sort((left, right) => left - right),
      top: [...top].sort((left, right) => left - right),
      bottom: [...bottom].sort((left, right) => left - right),
      edges,
    });
  }

  const laneCount = Math.max(
    1,
    ...rows.map((row) => {
      const used = [
        row.lane,
        ...row.through,
        ...row.top,
        ...row.bottom,
        ...row.edges.flatMap((edge) => [edge.from, edge.to]),
      ];
      return Math.max(...used) + 1;
    }),
  );
  return {
    rows: rows.map((row) => ({ ...row, laneCount })),
    laneCount,
  };
}

export function branchStatusLabel(state: string): string {
  switch (state) {
    case "synced":
      return "Synced";
    case "pending":
      return "Pending";
    case "local-only":
      return "Local only";
    case "diverged":
      return "Diverged";
    default:
      return state || "Pending";
  }
}

export type SegmentFields = {
  kind: TurnSegment["kind"];
  role: string;
  label: string;
  text: string;
  actor: string;
  target: string;
  input: string;
  output: string;
  status: string;
  name: string;
  mediaType: string;
  hash: string;
  bytes: string;
};

export function segmentFields(segment: TurnSegment): SegmentFields {
  if (segment.kind === "message") {
    return {
      kind: "message",
      role: segment.role,
      label: segment.label ?? "",
      text: segment.text,
      actor: "",
      target: "",
      input: "",
      output: "",
      status: "",
      name: "",
      mediaType: "",
      hash: "",
      bytes: "",
    };
  }
  if (segment.kind === "action") {
    return {
      kind: "action",
      role: "",
      label: "",
      text: "",
      actor: segment.actor ?? "",
      target: segment.target,
      input: segment.input ?? "",
      output: segment.output ?? "",
      status: segment.status ?? "",
      name: "",
      mediaType: "",
      hash: "",
      bytes: "",
    };
  }
  return {
    kind: "attachment",
    role: "",
    label: "",
    text: "",
    actor: "",
    target: "",
    input: "",
    output: "",
    status: "",
    name: segment.name,
    mediaType: segment.mediaType,
    hash: segment.hash,
    bytes: segment.bytes === undefined ? "" : `${segment.bytes} bytes`,
  };
}
