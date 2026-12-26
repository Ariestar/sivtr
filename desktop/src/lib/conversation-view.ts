/**
 * Framework-free conversation filtering shared by the native session view.
 * Keeps the same filter groups and counts as the former console presentation.
 */
import { PART_LABELS, statusTone, type StatusTone } from "./conversation";
import type { ConversationPart, PartCategory, SessionRecord } from "./types";

export type ConversationFilter = "all" | "message" | "tool" | "thinking" | "shell" | "error";

export const CONVERSATION_FILTERS: { key: ConversationFilter; label: string }[] = [
  { key: "all", label: "All" },
  { key: "message", label: "Messages" },
  { key: "tool", label: "Tools" },
  { key: "thinking", label: "Thinking" },
  { key: "shell", label: "Shell" },
  { key: "error", label: "Errors" },
];

export function conversationFilterOf(category: PartCategory): Exclude<ConversationFilter, "all"> {
  if (category === "user" || category === "assistant") return "message";
  if (category === "thinking") return "thinking";
  if (category === "shell") return "shell";
  if (category === "error") return "error";
  return "tool";
}

export function conversationFilterCounts(records: readonly SessionRecord[]) {
  const counts: Record<Exclude<ConversationFilter, "all">, number> = {
    message: 0,
    tool: 0,
    thinking: 0,
    shell: 0,
    error: 0,
  };
  let total = 0;
  for (const record of records) {
    for (const part of record.parts) {
      counts[conversationFilterOf(part.category)] += 1;
      total += 1;
    }
  }
  return { counts, total };
}

/** Parts visible under `filter`, paired with their record, preserving order. */
export function filterConversationRecords(
  records: readonly SessionRecord[],
  filter: ConversationFilter = "all",
): { records: SessionRecord[]; visibleParts: number; total: number } {
  if (records.length === 0) return { records: [], visibleParts: 0, total: 0 };
  const { counts, total } = conversationFilterCounts(records);
  const visibleParts = filter === "all" ? total : counts[filter];
  const visibleRecords = records
    .map((record) => ({
      ...record,
      parts: filter === "all"
        ? record.parts
        : record.parts.filter((part) => conversationFilterOf(part.category) === filter),
    }))
    .filter((record) => filter === "all" || record.parts.length > 0);
  return { records: visibleRecords, visibleParts, total };
}

export function visibleConversationFilters(records: readonly SessionRecord[]) {
  const { counts, total } = conversationFilterCounts(records);
  return CONVERSATION_FILTERS
    .filter((option) => option.key === "all" || counts[option.key] > 0)
    .map((option) => ({
      ...option,
      count: option.key === "all" ? total : counts[option.key],
    }));
}

export function partStatusLabel(part: Pick<ConversationPart, "status" | "exitCode">): StatusTone {
  return statusTone(part.status, part.exitCode);
}

export function partCategoryLabel(category: PartCategory): string {
  return PART_LABELS[category];
}
