import { CheckCircle2, CloudOff, HardDrive, TriangleAlert } from "lucide-react";
import type { SessionState } from "@/lib/types";

const map: Record<SessionState, { label: string; short: string; Icon: typeof CheckCircle2; className: string }> = {
  synced: { label: "SYNC", short: "S", Icon: CheckCircle2, className: "border-verified/30 text-verified" },
  changed: { label: "DIRTY", short: "D", Icon: TriangleAlert, className: "border-warn/30 text-warn" },
  local: { label: "LOC", short: "L", Icon: HardDrive, className: "border-rule text-muted" },
  unavailable: { label: "N/A", short: "?", Icon: CloudOff, className: "border-rule text-muted" },
};

export function StatusStamp({ state }: { state: SessionState }) {
  const { label, short, Icon, className } = map[state];
  return (
    <span className={`inline-flex shrink-0 items-center gap-1 rounded-sm border px-1.5 py-0.5 font-mono text-[10px] uppercase tracking-[0.08em] ${className}`}>
      <Icon className="h-3 w-3" aria-hidden="true" />
      <span className="hidden sm:inline" aria-hidden="true">{label}</span>
      <span className="sm:hidden" aria-hidden="true">{short}</span>
      <span className="sr-only">{state}</span>
    </span>
  );
}
