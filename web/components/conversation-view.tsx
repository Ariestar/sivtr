"use client";

import { useMemo, useState } from "react";
import {
  Bot,
  Brain,
  CheckCircle2,
  ChevronRight,
  CircleX,
  Clock3,
  FileOutput,
  MessageSquare,
  Sparkles,
  Terminal,
  UserRound,
  Wrench,
} from "lucide-react";
import type { ConversationPart, SessionRecord } from "@/lib/types";

const PART_META: Record<ConversationPart["category"], { label: string; Icon: typeof Bot; className: string }> = {
  user: { label: "User", Icon: UserRound, className: "text-ink" },
  assistant: { label: "Assistant", Icon: Bot, className: "text-ink" },
  thinking: { label: "Thinking", Icon: Brain, className: "text-muted" },
  skill: { label: "Skill", Icon: Sparkles, className: "text-ink" },
  "tool-call": { label: "Tool", Icon: Wrench, className: "text-muted" },
  "tool-output": { label: "Result", Icon: FileOutput, className: "text-muted" },
  shell: { label: "Shell", Icon: Terminal, className: "text-ink" },
  error: { label: "Error", Icon: CircleX, className: "text-danger" },
};

type PartFilter = "all" | "message" | "tool" | "thinking" | "shell" | "error";

const FILTERS: { key: PartFilter; label: string }[] = [
  { key: "all", label: "All" },
  { key: "message", label: "Messages" },
  { key: "tool", label: "Tools" },
  { key: "thinking", label: "Thinking" },
  { key: "shell", label: "Shell" },
  { key: "error", label: "Errors" },
];

function filterOf(category: ConversationPart["category"]): Exclude<PartFilter, "all"> {
  if (category === "user" || category === "assistant") return "message";
  if (category === "thinking") return "thinking";
  if (category === "shell") return "shell";
  if (category === "error") return "error";
  return "tool";
}

function matches(part: ConversationPart, filter: PartFilter) {
  return filter === "all" || filterOf(part.category) === filter;
}

type IndexedPart = { part: ConversationPart; index: number };
type VisibleRecord = Omit<SessionRecord, "parts"> & { parts: IndexedPart[] };

export function ConversationView({ records }: { records: SessionRecord[] }) {
  const [filter, setFilter] = useState<PartFilter>("all");
  const counts = useMemo(() => {
    const next: Record<Exclude<PartFilter, "all">, number> = { message: 0, tool: 0, thinking: 0, shell: 0, error: 0 };
    for (const record of records) for (const part of record.parts) next[filterOf(part.category)] += 1;
    return next;
  }, [records]);
  const totalParts = Object.values(counts).reduce((sum, value) => sum + value, 0);
  const visibleParts = filter === "all" ? totalParts : counts[filter];
  const visibleRecords: VisibleRecord[] = records
    .map((record) => ({
      ...record,
      parts: record.parts
        .map((part, index) => ({ part, index }))
        .filter(({ part }) => matches(part, filter)),
    }))
    .filter((record) => filter === "all" || record.parts.length > 0);

  if (records.length === 0) {
    return <div className="flex items-center gap-2 py-6 text-xs text-muted"><MessageSquare className="h-3.5 w-3.5" /></div>;
  }
  return (
    <div>
      <div className="mb-2 flex flex-wrap items-center gap-1 border-b border-rule pb-2">
        {FILTERS.filter((option) => option.key === "all" || counts[option.key] > 0).map((option) => (
          <button
            key={option.key}
            type="button"
            onClick={() => setFilter(option.key)}
            aria-pressed={filter === option.key}
            className={`inline-flex h-6 items-center gap-1 rounded-sm px-2 text-[10px] ${filter === option.key ? "bg-ink text-paper" : "border border-rule text-muted hover:text-ink"}`}
          >
            {option.label}
            <span className="font-mono tabular">{option.key === "all" ? totalParts : counts[option.key]}</span>
          </button>
        ))}
        <span className="ml-auto font-mono text-[10px] text-muted">{visibleParts} / {totalParts} parts</span>
      </div>
      {visibleRecords.length === 0 ? (
        <p className="py-6 text-center text-xs text-muted">No parts match this filter in the loaded records.</p>
      ) : (
        visibleRecords.map((record, index) => <RecordItem key={record.workRef} record={record} defaultOpen={index === 0} />)
      )}
    </div>
  );
}

type StatusTone = "success" | "failure" | "pending";

function statusTone(status: string, exitCode: number | null): StatusTone {
  const value = status.toLowerCase();
  if (value.includes("fail") || value.includes("error") || value.includes("cancel") || (exitCode !== null && exitCode !== 0)) return "failure";
  if (value.includes("complete") || value.includes("success") || value === "ok" || value === "done") return "success";
  return "pending";
}

function StatusIcon({ tone, label = true }: { tone: StatusTone; label?: boolean }) {
  const icon = tone === "failure"
    ? <CircleX className="h-3 w-3 text-danger" aria-hidden="true" />
    : tone === "success"
      ? <CheckCircle2 className="h-3 w-3 text-verified" aria-hidden="true" />
      : <Clock3 className="h-3 w-3 text-muted" aria-hidden="true" />;
  return <>{icon}{label ? <span className="sr-only">{tone}</span> : null}</>;
}

function RecordItem({ record, defaultOpen }: { record: VisibleRecord; defaultOpen: boolean }) {
  const tone = statusTone(record.outcome, record.exitCode);
  return (
    <details className="group border-b border-rule/70 py-2" open={defaultOpen}>
      <summary className="flex cursor-pointer list-none items-start gap-2 text-[11px] [&::-webkit-details-marker]:hidden">
        <ChevronRight className="mt-0.5 h-3 w-3 shrink-0 text-muted transition-transform group-open:rotate-90" />
        <span className="w-7 shrink-0 font-mono text-[10px] text-muted">#{record.idx + 1}</span>
        <span className="min-w-0 flex-1"><span className="clamp-2 block font-medium text-ink">{record.title}</span><span className="mt-0.5 block font-mono text-[10px] text-muted">{record.workRef}</span></span>
        <span className="hidden font-mono text-[10px] text-muted sm:block">{record.at}</span>
        {record.outcome !== "unknown" ? <span className="flex shrink-0 items-center gap-1 font-mono text-[10px] text-muted"><StatusIcon tone={tone} label={false} />{record.outcome}</span> : null}
      </summary>
      <div className="ml-5 space-y-1 border-l border-rule pl-3">
        {record.parts.map(({ part, index }) => <PartCard key={`${record.workRef}-${part.seq}-${part.category}-${index}`} part={part} />)}
      </div>
    </details>
  );
}

function PartCard({ part }: { part: ConversationPart }) {
  const meta = PART_META[part.category];
  const tone = statusTone(part.status, part.exitCode);
  return (
    <details className="group/part border-b border-rule/50 py-1.5">
      <summary className="flex cursor-pointer list-none flex-wrap items-center gap-2 font-mono text-[10px] text-muted [&::-webkit-details-marker]:hidden">
        <ChevronRight className="h-3 w-3 transition-transform group-open/part:rotate-90" />
        <meta.Icon className={`h-3 w-3 ${meta.className}`} />
        <span className={`${meta.className}`}>{meta.label}</span>
        <span>{part.target}</span>
        {part.title ? <span className="clamp-2 max-w-[45%] text-ink/70">{part.title}</span> : null}
        <span className="ml-auto">{part.at}</span>
        <StatusIcon tone={tone} />
      </summary>
      {part.input ? <pre className="scroll-pane mt-1 max-h-40 overflow-auto whitespace-pre-wrap rounded-sm bg-surface p-2 font-mono text-[10px] text-ink/80">{part.input}</pre> : null}
      {part.output ? <pre className="scroll-pane mt-1 max-h-52 overflow-auto whitespace-pre-wrap rounded-sm border border-rule bg-card p-2 font-mono text-[10px] text-ink/80">{part.output}</pre> : null}
    </details>
  );
}
