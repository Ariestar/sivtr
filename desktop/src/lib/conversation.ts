/**
 * Framework-free conversation projection for the desktop session view and the
 * public share renderer. Both surfaces label and group parts the same way.
 */
import type { ConversationPart, PartCategory, SessionRecord } from "./types";

export type DecodedPart = {
  seq?: number;
  occurred_at?: string;
  kind?: string;
  role?: string;
  actor?: string;
  target?: unknown;
  title?: string;
  content?: unknown;
  input?: unknown;
  output?: unknown;
  status?: string | { [key: string]: unknown };
  exit_code?: number | null;
};

export type DecodedRecord = {
  work_ref?: string;
  title?: string;
  time?: { started_at?: string; ended_at?: string };
  status?: { outcome?: string; exit_code?: number | null } | string;
  parts?: DecodedPart[];
};

export const PART_LABELS: Record<PartCategory, string> = {
  user: "User",
  assistant: "Assistant",
  thinking: "Thinking",
  skill: "Skill",
  "tool-call": "Tool",
  "tool-output": "Result",
  shell: "Shell",
  error: "Error",
};

export function valueText(value: unknown): string {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) {
    return value
      .map((item) => valueText((item as { content?: unknown })?.content ?? item))
      .filter((text) => text.length > 0)
      .join("\n");
  }
  if (!value || typeof value !== "object") return "";
  const record = value as Record<string, unknown>;
  if (record.Text && typeof record.Text === "object") {
    const content = (record.Text as { content?: unknown }).content;
    if (typeof content === "string") return content;
  }
  if ("Json" in record) return JSON.stringify(record.Json, null, 2);
  if ("Ansi" in record) return valueText(record.Ansi);
  return JSON.stringify(value, null, 2);
}

export function targetText(target: unknown): string {
  if (typeof target === "string") return target;
  if (!target || typeof target !== "object") return "action";
  const record = target as Record<string, unknown>;
  if (record.Tool && typeof record.Tool === "object") {
    const name = (record.Tool as { name?: unknown }).name;
    return typeof name === "string" ? name : "tool";
  }
  if (record.Mcp && typeof record.Mcp === "object") {
    const mcp = record.Mcp as { server?: unknown; tool?: unknown };
    return `${String(mcp.server ?? "mcp")}:${String(mcp.tool ?? "tool")}`;
  }
  if (record.Agent && typeof record.Agent === "object") {
    return String((record.Agent as { name?: unknown }).name ?? "agent");
  }
  return Object.keys(record)[0] ?? "action";
}

export function partCategory(part: DecodedPart): PartCategory {
  const status = typeof part.status === "string" ? part.status.toLowerCase() : "";
  if (status.includes("fail") || status.includes("cancel")) return "error";
  if (part.kind === "message") {
    if (part.role === "assistant") return "assistant";
    if (part.role === "system") return "skill";
    if (part.role === "reasoning") return "thinking";
    return "user";
  }
  const target = targetText(part.target).toLowerCase();
  if (target === "shell") return "shell";
  if (!part.input && part.output) return "tool-output";
  return "tool-call";
}

export type StatusTone = "success" | "failure" | "pending";

export function statusTone(status: string, exitCode: number | null): StatusTone {
  const value = status.toLowerCase();
  if (value.includes("fail") || value.includes("error") || value.includes("cancel") || (exitCode !== null && exitCode !== 0)) return "failure";
  if (value.includes("complete") || value.includes("success") || value === "ok" || value === "done") return "success";
  return "pending";
}

export function displayTime(value?: string | null) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleTimeString("en-GB", { hour12: false, hour: "2-digit", minute: "2-digit" });
}

const PART_TEXT_LIMIT = 16_384;
const RECORD_TEXT_BUDGET = 64 * 1024;
const TITLE_LIMIT = 512;
const TRUNCATION_MARKER = "\n\n[truncated in session view]";

function takeText(value: string, limit: number) {
  if (value.length <= limit) return { text: value, used: value.length };
  return { text: `${value.slice(0, limit)}${TRUNCATION_MARKER}`, used: limit };
}

function clipTitle(value: string) {
  return takeText(value, TITLE_LIMIT).text;
}

export function sessionRecordFromDecoded(
  provider: string,
  sessionId: string,
  idx: number,
  record: DecodedRecord,
): SessionRecord {
  const sourceParts = record.parts ?? [];
  const parts: ConversationPart[] = [];
  let remaining = RECORD_TEXT_BUDGET;
  let omitted = 0;
  for (let index = 0; index < sourceParts.length; index += 1) {
    if (remaining <= 0) {
      omitted = sourceParts.length - index;
      break;
    }
    const part = sourceParts[index];
    const input = takeText(valueText(part.content ?? part.input), Math.min(PART_TEXT_LIMIT, remaining));
    remaining -= input.used;
    const output = takeText(valueText(part.output), Math.min(PART_TEXT_LIMIT, remaining));
    remaining -= output.used;
    parts.push({
      seq: part.seq ?? 0,
      at: displayTime(part.occurred_at ?? record.time?.started_at),
      kind: part.kind === "message" ? "message" as const : "action" as const,
      category: partCategory(part),
      role: part.role ?? (part.kind === "message" ? "message" : part.actor ?? "agent"),
      actor: part.actor ?? "—",
      target: part.kind === "message" ? "message" : targetText(part.target),
      title: part.title ?? "",
      input: input.text,
      output: output.text,
      status: typeof part.status === "string" ? part.status : part.status ? JSON.stringify(part.status) : "—",
      exitCode: part.exit_code ?? null,
    } satisfies ConversationPart);
  }
  if (omitted > 0) {
    parts.push({
      seq: parts.length,
      at: "",
      kind: "action",
      category: "tool-output",
      role: "system",
      actor: "system",
      target: "session",
      title: `${omitted} parts omitted in session view`,
      input: TRUNCATION_MARKER.trim(),
      output: "",
      status: "done",
      exitCode: null,
    });
  }
  const status = typeof record.status === "string" ? record.status : record.status?.outcome ?? "unknown";
  const exitCode = typeof record.status === "string" ? null : record.status?.exit_code ?? null;
  return {
    idx,
    workRef: record.work_ref ?? `${provider}/${sessionId}/${idx}`,
    title: clipTitle(record.title || parts[0]?.title || `Record ${idx + 1}`),
    at: displayTime(record.time?.started_at ?? record.time?.ended_at),
    outcome: status,
    exitCode,
    parts,
  };
}
