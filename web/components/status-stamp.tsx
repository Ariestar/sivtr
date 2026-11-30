import { CheckCircle2, CloudDownload, HardDrive, TriangleAlert } from "lucide-react";
import type { SessionState } from "@/lib/types";

const map: Record<SessionState, { label: string; short: string; Icon: typeof CheckCircle2; className: string }> = {
  synced: { label: "SYNC", short: "S", Icon: CheckCircle2, className: "border-verified/30 text-verified" },
  conflict: { label: "CNFL", short: "C", Icon: TriangleAlert, className: "border-danger/30 text-danger" },
  remote: { label: "RMTE", short: "R", Icon: CloudDownload, className: "border-rule text-muted" },
  local: { label: "LOC", short: "L", Icon: HardDrive, className: "border-rule text-muted" },
};

export function StatusStamp({ state }: { state: SessionState }) {
  const { label, short, Icon, className } = map[state];
  return (
    <span className={`inline-flex shrink-0 items-center gap-1 rounded-sm border px-1.5 py-0.5 font-mono text-[10px] uppercase tracking-[0.08em] ${className}`} aria-label={state}>
      <Icon className="h-3 w-3" />
      <span className="hidden sm:inline">{label}</span>
      <span className="sm:hidden">{short}</span>
    </span>
  );
}
