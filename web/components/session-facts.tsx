import { formatBytes } from "@/lib/utils";
import type { Session } from "@/lib/types";

const compact = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });

function formatDateTime(value: string | null) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString("en-GB", { month: "short", day: "2-digit", hour: "2-digit", minute: "2-digit" });
}

export function SessionFacts({ session }: { session: Session }) {
  const facts: { label: string; value: string; title?: string }[] = [
    { label: "Provider", value: session.provider },
    { label: "Workspace", value: session.workspace, title: session.workspace },
    ...(session.project && session.project !== "—" ? [{ label: "Project", value: session.project, title: session.project }] : []),
    ...(session.startedAt ? [{ label: "Started", value: formatDateTime(session.startedAt), title: session.startedAt }] : []),
    ...(session.endedAt ? [{ label: "Ended", value: formatDateTime(session.endedAt), title: session.endedAt }] : []),
    ...(session.duration !== "—" ? [{ label: "Duration", value: session.duration }] : []),
    ...(session.records > 0 ? [{ label: "Records", value: String(session.records) }] : []),
    ...(session.sizeBytes > 0 ? [{ label: "Size", value: formatBytes(session.sizeBytes) }] : []),
    ...(session.models.length ? [{ label: "Models", value: session.models.join(", "), title: session.models.join(", ") }] : []),
    ...(session.inputTokens + session.outputTokens + session.cacheReadTokens > 0 ? [{ label: "Tokens", value: compact.format(session.inputTokens + session.outputTokens + session.cacheReadTokens) }] : []),
    ...(session.cloudGeneration ? [{ label: "Cloud generation", value: `G${session.cloudGeneration}` }] : []),
    ...(session.starred ? [{ label: "Starred", value: "yes" }] : []),
  ];
  return (
    <dl className="grid grid-cols-2 border-b border-rule sm:grid-cols-3 lg:grid-cols-4" aria-label="Session metadata">
      {facts.map((fact) => (
        <div key={fact.label} className="min-w-0 border-b border-r border-rule/70 bg-card px-4 py-2.5">
          <dt className="truncate font-mono text-[10px] uppercase tracking-[0.06em] text-muted">{fact.label}</dt>
          <dd className="mt-1 truncate font-mono text-[11px] leading-5 text-ink" title={fact.title ?? fact.value}>{fact.value}</dd>
        </div>
      ))}
    </dl>
  );
}
