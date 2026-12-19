import { CheckCircle2, CloudOff, HardDrive, LoaderCircle, TriangleAlert } from "lucide-react";
import { cn } from "@/lib/utils";
import type { SessionState } from "@/lib/types";

const map: Record<SessionState, { label: string; short: string; description: string; Icon: typeof CheckCircle2; className: string }> = {
  loading: { label: "CHECK", short: "…", description: "checking cloud state", Icon: LoaderCircle, className: "border-rule bg-surface text-muted [&_svg]:animate-spin" },
  synced: { label: "BOTH", short: "B", description: "synced locally and in cloud", Icon: CheckCircle2, className: "border-verified/30 bg-verified/5 text-verified" },
  changed: { label: "BOTH*", short: "B*", description: "local changes pending upload", Icon: TriangleAlert, className: "border-warn/30 bg-warn/5 text-warn" },
  local: { label: "LOCAL", short: "L", description: "local only", Icon: HardDrive, className: "border-rule bg-surface text-muted" },
  unavailable: { label: "N/A", short: "?", description: "cloud state unavailable", Icon: CloudOff, className: "border-rule bg-surface text-muted" },
};

export function StatusStamp({ state }: { state: SessionState }) {
  const { label, short, description, Icon, className } = map[state];
  return (
    <span
      title={description}
      className={cn(
        "inline-flex shrink-0 items-center gap-1 rounded-sm border px-1.5 py-0.5 font-mono text-[10px] leading-4 tracking-[0.06em] uppercase",
        className,
      )}
    >
      <Icon className="h-3 w-3" aria-hidden="true" />
      <span className="hidden sm:inline" aria-hidden="true">{label}</span>
      <span className="sm:hidden" aria-hidden="true">{short}</span>
      <span className="sr-only">{description}</span>
    </span>
  );
}
