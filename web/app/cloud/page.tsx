"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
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
import { IconButton } from "@/components/ui/icon-button";
import { Skeleton } from "@/components/ui/skeleton";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { fetchJson } from "@/lib/utils";
import type { CloudStatus, Session } from "@/lib/types";

export default function CloudPage() {
  const queryClient = useQueryClient();
  const router = useRouter();
  const { data, isLoading, isError, refetch } = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
  });
  const local = useQuery<{ sessions: Session[] }>({
    queryKey: ["sessions"],
    queryFn: () => fetchJson<{ sessions: Session[] }>("/api/sessions"),
  });
  const cloud = data?.cloudStatus ?? null;
  const sync = useMutation({
    mutationFn: () => fetchJson<Record<string, unknown>>("/api/sync", { method: "POST" }),
    onSuccess: () => {
      toast.success("Sync complete");
      queryClient.invalidateQueries();
      router.refresh();
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Sync failed"),
  });

  if (isLoading) return <Skeleton className="h-[420px] w-full" />;
  if (isError) return (
    <div className="flex items-center justify-between border border-rule bg-card px-4 py-3">
      <div className="flex items-center gap-2 text-xs text-muted"><AlertTriangle className="h-4 w-4 text-danger" /> unavailable</div>
      <IconButton label="Retry" onClick={() => refetch()}><RefreshCw className="h-3.5 w-3.5" /></IconButton>
    </div>
  );
  if (!cloud) {
    const sessions = local.data?.sessions;
    const localValue = (value: number | undefined) => local.isLoading ? "…" : local.isError ? "—" : String(value ?? 0);
    const providers = sessions ? new Set(sessions.map((session) => session.provider)).size : undefined;
    return (
      <div className="border border-rule bg-card">
        <div className="flex h-11 items-center justify-between border-b border-rule px-3">
          <div className="flex items-center gap-2 text-xs text-muted"><CloudOff className="h-4 w-4" /> offline</div>
          <code className="rounded-sm bg-surface px-2 py-1 font-mono text-[10px]">sivtr sync init --remote …</code>
        </div>
        <div className="grid grid-cols-3 divide-x divide-rule">
          {[
            { Icon: Database, label: "Local sessions", value: localValue(sessions?.length) },
            { Icon: Layers3, label: "Providers", value: localValue(providers) },
            { Icon: HardDrive, label: "Mode", value: "local" },
          ].map(({ Icon, label, value }) => (
            <Tooltip key={label}>
              <TooltipTrigger asChild>
                <div tabIndex={0} className="flex h-24 flex-col items-center justify-center gap-2 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent">
                  <Icon className="h-4 w-4 text-muted" aria-hidden="true" />
                  <span className="sr-only">{label}: </span>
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
          <IconButton label="Sync now" onClick={() => sync.mutate()} disabled={sync.isPending}>
            <RefreshCw className={`h-3.5 w-3.5 ${sync.isPending ? "animate-spin" : ""}`} />
          </IconButton>
        </div>
        <div className="grid grid-cols-2 divide-x divide-y divide-rule sm:grid-cols-3">
          {cells.map(({ Icon, label, value, tone }) => (
            <Tooltip key={label}>
              <TooltipTrigger asChild>
                <div tabIndex={0} className="min-w-0 px-3 py-3 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent">
                  <Icon className={`h-3.5 w-3.5 ${tone}`} aria-hidden="true" />
                  <div className="mt-1 truncate font-mono text-xs text-ink"><span className="sr-only">{label}: </span>{value}</div>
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
