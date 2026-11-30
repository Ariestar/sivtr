"use client";

import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  Cloud,
  CloudOff,
  Database,
  GitBranch,
  HardDrive,
  KeyRound,
  Layers3,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { IconButton } from "@/components/ui/icon-button";
import { Skeleton } from "@/components/ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { CloudStatus, Session } from "@/lib/types";

export default function CloudPage() {
  const { data, isLoading, isError, refetch } = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: async () => (await fetch("/api/cloud")).json(),
  });
  const local = useQuery<{ sessions: Session[] }>({
    queryKey: ["sessions"],
    queryFn: async () => (await fetch("/api/sessions")).json(),
  });
  const cloud = data?.cloudStatus ?? null;

  if (isLoading) return <Skeleton className="h-[420px] w-full" />;
  if (isError) return (
    <div className="flex items-center justify-between border border-rule bg-card px-4 py-3">
      <div className="flex items-center gap-2 text-xs text-muted"><AlertTriangle className="h-4 w-4 text-danger" /> unavailable</div>
      <IconButton label="Retry" onClick={() => refetch()}><RefreshCw className="h-3.5 w-3.5" /></IconButton>
    </div>
  );
  if (!cloud) {
    const sessions = local.data?.sessions ?? [];
    const providers = new Set(sessions.map((session) => session.provider)).size;
    return (
      <div className="border border-rule bg-card">
        <div className="flex h-11 items-center justify-between border-b border-rule px-3">
          <div className="flex items-center gap-2 text-xs text-muted"><CloudOff className="h-4 w-4" /> offline</div>
          <code className="rounded-sm bg-surface px-2 py-1 font-mono text-[10px]">sivtr sync init --remote …</code>
        </div>
        <div className="grid grid-cols-3 divide-x divide-rule">
          {[
            { Icon: Database, label: "Local sessions", value: sessions.length },
            { Icon: Layers3, label: "Providers", value: providers },
            { Icon: HardDrive, label: "Mode", value: "local" },
          ].map(({ Icon, label, value }) => (
            <Tooltip key={label}>
              <TooltipTrigger asChild>
                <div className="flex h-24 flex-col items-center justify-center gap-2" aria-label={`${label}: ${value}`}>
                  <Icon className="h-4 w-4 text-muted" />
                  <span className="font-mono text-xs tabular text-ink">{value}</span>
                </div>
              </TooltipTrigger>
              <TooltipContent>{label}</TooltipContent>
            </Tooltip>
          ))}
        </div>
      </div>
    );
  }

  const cells = [
    { Icon: Cloud, label: "Remote", value: cloud.remote?.split("/").filter(Boolean).slice(-1)[0] ?? "—", tone: "text-verified" },
    { Icon: KeyRound, label: "Key", value: "managed", tone: "text-muted" },
    { Icon: ShieldCheck, label: "Decrypt", value: "server", tone: "text-muted" },
    { Icon: GitBranch, label: "Generation", value: String(cloud.generation), tone: "text-ink" },
    { Icon: Database, label: "Remote sessions", value: String(cloud.remoteSessions), tone: "text-ink" },
    { Icon: HardDrive, label: "Local sessions", value: String(cloud.localSessions), tone: "text-ink" },
  ];
  const issues = [
    ...cloud.changed.map((label) => ({ kind: "changed", label })),
    ...cloud.missing.map((label) => ({ kind: "missing", label })),
  ];

  return (
    <div className="grid grid-cols-1 gap-3 lg:grid-cols-[minmax(0,1.2fr)_minmax(320px,.8fr)]">
      <section className="border border-rule bg-card">
        <div className="flex h-11 items-center justify-between border-b border-rule px-3">
          <Cloud className="h-4 w-4 text-verified" />
          <div className="flex gap-1">
            <IconButton label="Sync"><RefreshCw className="h-3.5 w-3.5" /></IconButton>
            <Tooltip>
              <TooltipTrigger asChild><Button variant="outline" size="icon" aria-label="Verify"><CheckCircle2 className="h-3.5 w-3.5" /></Button></TooltipTrigger>
              <TooltipContent>Verify</TooltipContent>
            </Tooltip>
          </div>
        </div>
        <div className="grid grid-cols-2 divide-x divide-y divide-rule sm:grid-cols-3">
          {cells.map(({ Icon, label, value, tone }) => (
            <Tooltip key={label}>
              <TooltipTrigger asChild>
                <div className="min-w-0 px-3 py-3" aria-label={`${label}: ${value}`}>
                  <Icon className={`h-3.5 w-3.5 ${tone}`} />
                  <div className="mt-1 truncate font-mono text-xs text-ink">{value}</div>
                </div>
              </TooltipTrigger>
              <TooltipContent>{label}</TooltipContent>
            </Tooltip>
          ))}
        </div>
      </section>

      <section className="border border-rule bg-card">
        <div className="flex h-11 items-center justify-between border-b border-rule px-3">
          <GitBranch className="h-4 w-4 text-muted" />
          <span className="rounded-sm border border-rule px-1.5 py-0.5 font-mono text-[10px] text-muted">{issues.length}</span>
        </div>
        {issues.length === 0 ? (
          <div className="flex h-32 items-center justify-center"><CheckCircle2 className="h-5 w-5 text-verified" /></div>
        ) : (
          <div className="max-h-72 overflow-auto">
            {issues.map((issue) => (
              <div key={`${issue.kind}-${issue.label}`} className="flex items-start gap-2 border-b border-rule/70 px-3 py-2.5 last:border-b-0">
                <AlertTriangle className={`mt-0.5 h-3.5 w-3.5 ${issue.kind === "changed" ? "text-danger" : "text-warn"}`} />
                <div className="min-w-0"><span className="font-mono text-[10px] uppercase text-muted">{issue.kind}</span><div className="break-all font-mono text-[10px] text-ink">{issue.label}</div></div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
