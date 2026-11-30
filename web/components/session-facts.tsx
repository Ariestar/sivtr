import {
  Activity,
  Bot,
  CalendarClock,
  Cloud,
  Cpu,
  Database,
  FolderGit2,
  HardDrive,
  Star,
  Timer,
} from "lucide-react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { formatBytes } from "@/lib/utils";
import type { Session } from "@/lib/types";

const compact = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });

function formatDateTime(value: string | null) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return date.toLocaleString("en-GB", { month: "short", day: "2-digit", hour: "2-digit", minute: "2-digit" });
}

function Fact({ icon: Icon, label, value }: { icon: typeof Cloud; label: string; value: string }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <div tabIndex={0} className="flex min-w-0 items-center gap-2 px-3 py-2 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent">
          <Icon className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
          <span className="sr-only">{label}: </span>
          <span className="truncate font-mono text-[10px] text-ink">{value}</span>
        </div>
      </TooltipTrigger>
      <TooltipContent className="max-w-xs break-all">{label}: {value}</TooltipContent>
    </Tooltip>
  );
}

export function SessionFacts({ session }: { session: Session }) {
  const facts = [
    { Icon: Bot, label: "Provider", value: session.provider },
    { Icon: FolderGit2, label: "Workspace", value: session.workspace },
    ...(session.project && session.project !== "—" ? [{ Icon: FolderGit2, label: "Project", value: session.project }] : []),
    ...(session.startedAt ? [{ Icon: CalendarClock, label: "Started", value: formatDateTime(session.startedAt) }] : []),
    ...(session.endedAt ? [{ Icon: CalendarClock, label: "Ended", value: formatDateTime(session.endedAt) }] : []),
    ...(session.duration !== "—" ? [{ Icon: Timer, label: "Duration", value: session.duration }] : []),
    ...(session.records > 0 ? [{ Icon: Database, label: "Records", value: String(session.records) }] : []),
    ...(session.sizeBytes > 0 ? [{ Icon: HardDrive, label: "Size", value: formatBytes(session.sizeBytes) }] : []),
    ...(session.models.length ? [{ Icon: Cpu, label: "Models", value: session.models.join(", ") }] : []),
    ...(session.inputTokens + session.outputTokens + session.cacheReadTokens > 0 ? [{ Icon: Activity, label: "Tokens", value: compact.format(session.inputTokens + session.outputTokens + session.cacheReadTokens) }] : []),
    ...(session.cloudGeneration ? [{ Icon: Cloud, label: "Cloud generation", value: `G${session.cloudGeneration}` }] : []),
    ...(session.starred ? [{ Icon: Star, label: "Starred", value: "yes" }] : []),
  ];
  return (
    <div className="grid grid-cols-2 divide-x divide-y divide-rule border-b border-rule">
      {facts.map((fact) => <Fact key={fact.label} icon={fact.Icon} label={fact.label} value={fact.value} />)}
    </div>
  );
}
