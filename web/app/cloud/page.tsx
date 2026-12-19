"use client";

import Link from "next/link";
import { useMemo, type ReactNode } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
import {
  AlertTriangle,
  ArrowLeftRight,
  Check,
  CheckCircle2,
  Cloud,
  CloudDownload,
  CloudOff,
  Copy,
  HardDrive,
  LockKeyhole,
  RefreshCw,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { IconButton } from "@/components/ui/icon-button";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { Skeleton } from "@/components/ui/skeleton";
import { cn, fetchJson, formatBytes } from "@/lib/utils";
import type { CloudStatus, Session } from "@/lib/types";

const compact = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 });
const setupCommand = "sivtr sync init --remote file:///path/to/sivtr-cloud";

type IssueKind = "changed" | "missing";
type Issue = { kind: IssueKind; id: string; session?: Session };

function remoteKind(remote: string | null | undefined) {
  if (!remote) return "not connected";
  if (remote.startsWith("file://")) return "local folder";
  if (remote.startsWith("s3://")) return "object storage";
  return "cloud library";
}

function dateLabel(value: string | null) {
  return value ? value.slice(0, 10) : "—";
}

function CloudStatusBadge({
  loading,
  error,
  connected,
  pending,
  syncing,
}: {
  loading: boolean;
  error: boolean;
  connected: boolean;
  pending: number;
  syncing: boolean;
}) {
  if (loading) return <Badge><RefreshCw className="h-3 w-3 animate-spin" aria-hidden="true" />Checking</Badge>;
  if (error) return <Badge variant="danger"><CloudOff className="h-3 w-3" aria-hidden="true" />Unavailable</Badge>;
  if (!connected) return <Badge><CloudOff className="h-3 w-3" aria-hidden="true" />Not connected</Badge>;
  if (syncing) return <Badge><RefreshCw className="h-3 w-3 animate-spin" aria-hidden="true" />Syncing</Badge>;
  if (pending > 0) return <Badge variant="warning"><AlertTriangle className="h-3 w-3" aria-hidden="true" />Connected · {pending} pending</Badge>;
  return <Badge variant="verified"><Check className="h-3 w-3" aria-hidden="true" />Connected</Badge>;
}

function SummaryRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-start justify-between gap-3 text-[11px]">
      <dt className="shrink-0 leading-5 text-muted">{label}</dt>
      <dd className="min-w-0 text-right leading-5 text-ink">{children}</dd>
    </div>
  );
}

function ConnectionRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[88px_minmax(0,1fr)] items-start gap-3 px-4 py-2.5">
      <dt className="text-[11px] leading-5 text-muted">{label}</dt>
      <dd className="min-w-0 break-all font-mono text-[11px] leading-5 text-ink">{children}</dd>
    </div>
  );
}

function LoadingPanels() {
  return (
    <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1.4fr)_minmax(320px,.6fr)]">
      <Panel className="flex flex-col">
        <PanelHeader icon={ArrowLeftRight} title="Queue" actions={<div className="flex gap-1"><Skeleton className="h-4 w-9" /><Skeleton className="h-4 w-9" /></div>} />
        <div className="flex-1 space-y-3 p-4">
          <Skeleton className="h-10 w-full" />
          <Skeleton className="h-10 w-full" />
          <Skeleton className="h-10 w-full" />
          <Skeleton className="h-10 w-full" />
        </div>
      </Panel>
      <Panel>
        <PanelHeader icon={LockKeyhole} title="Connection" />
        {[0, 1, 2, 3, 4].map((row) => (
          <div key={row} className="border-t border-rule px-4 py-2.5 first:border-t-0">
            <Skeleton className="h-2.5 w-16" />
            <Skeleton className="mt-1.5 h-3 w-32" />
          </div>
        ))}
      </Panel>
    </div>
  );
}

export default function CloudPage() {
  const queryClient = useQueryClient();
  const router = useRouter();
  // Status hashes every local session, so keep local data and panel skeletons visible while it resolves.
  const cloudQuery = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    staleTime: 60_000,
  });
  const local = useQuery<{ sessions: Session[] }>({
    queryKey: ["sessions"],
    queryFn: () => fetchJson<{ sessions: Session[] }>("/api/sessions"),
  });
  const cloud = cloudQuery.data?.cloudStatus ?? null;
  const sessions = local.data?.sessions;

  const summary = useMemo(() => {
    const list = sessions ?? [];
    let bytes = 0;
    for (const session of list) bytes += session.sizeBytes;
    return { sessions: list.length, bytes };
  }, [sessions]);

  const byId = useMemo(() => new Map((sessions ?? []).map((session) => [session.id, session])), [sessions]);
  const issues = useMemo<Issue[]>(() => {
    if (!cloud) return [];
    return [
      ...cloud.changed.map((id) => ({ kind: "changed" as const, id, session: byId.get(id) })),
      ...cloud.missing.map((id) => ({ kind: "missing" as const, id, session: byId.get(id) })),
    ];
  }, [cloud, byId]);

  const sync = useMutation({
    mutationFn: () => fetchJson<{ pushed?: { sessions_written?: number }; pulled?: { sessions_added?: number } }>("/api/sync", { method: "POST" }),
    onSuccess: (result) => {
      const pushed = result.pushed?.sessions_written ?? 0;
      const pulled = result.pulled?.sessions_added ?? 0;
      const parts = [pushed ? `${pushed} uploaded` : "", pulled ? `${pulled} pulled` : ""].filter(Boolean);
      toast.success(parts.length ? `Synced ${parts.join(", ")}` : "Already in sync");
      queryClient.invalidateQueries({ queryKey: ["cloud"] });
      queryClient.invalidateQueries({ queryKey: ["sessions"] });
      router.refresh();
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Sync failed"),
  });

  async function copyRemote() {
    if (!cloud?.remote) return;
    try {
      await navigator.clipboard.writeText(cloud.remote);
      toast.success("Remote path copied");
    } catch {
      toast.error("Copy failed");
    }
  }

  async function copySetup() {
    try {
      await navigator.clipboard.writeText(setupCommand);
      toast.success("Command copied");
    } catch {
      toast.error("Copy failed");
    }
  }

  const localInCloud = cloud ? Math.max(0, cloud.localSessions - cloud.missing.length) : 0;
  const cloudOnly = cloud ? Math.max(0, cloud.remoteSessions - localInCloud) : 0;
  const coverage = cloud && cloud.localSessions > 0 ? Math.round((localInCloud / cloud.localSessions) * 100) : 0;
  const issuesPending = issues.length + cloudOnly;
  const busy = sync.isPending || cloudQuery.isFetching;

  return (
    <div className="space-y-4">
      <Panel>
        <PanelHeader
          icon={Cloud}
          title="Cloud library"
          actions={
            <CloudStatusBadge
              loading={cloudQuery.isLoading}
              error={cloudQuery.isError}
              connected={Boolean(cloud)}
              pending={issuesPending}
              syncing={sync.isPending}
            />
          }
        />

        {cloudQuery.isError ? (
          <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-4">
            <p role="alert" className="flex items-center gap-2 text-xs text-danger">
              <AlertTriangle className="h-4 w-4 shrink-0" aria-hidden="true" />
              Cloud status unavailable. Local sessions remain available.
            </p>
            <Button size="sm" variant="outline" disabled={cloudQuery.isFetching} onClick={() => cloudQuery.refetch()}>
              <RefreshCw className={cn("h-3.5 w-3.5", cloudQuery.isFetching && "animate-spin")} aria-hidden="true" /> Retry
            </Button>
          </div>
        ) : cloudQuery.isLoading ? (
          <div className="grid grid-cols-1 divide-y divide-rule md:grid-cols-2 md:divide-x md:divide-y-0">
            <div className="space-y-3 p-4">
              <Skeleton className="h-4 w-32" />
              <Skeleton className="h-6 w-24" />
              <Skeleton className="h-3 w-full" />
              <Skeleton className="h-3 w-2/3" />
            </div>
            <div className="space-y-3 p-4">
              <Skeleton className="h-4 w-28" />
              <Skeleton className="h-6 w-24" />
              <Skeleton className="h-3 w-full" />
              <Skeleton className="h-3 w-2/3" />
            </div>
          </div>
        ) : !cloud ? (
          <>
            <div className="space-y-3 px-4 py-4">
              <div className="max-w-2xl space-y-1">
                <p className="text-[13px] font-medium text-ink">This device is local-only</p>
                <p className="text-xs leading-5 text-muted">
                  Sessions stay in the local archive on this device. Initialize an encrypted remote to sync and restore them across devices, or connect an existing remote from the CLI.
                </p>
              </div>
              <div className="flex min-w-0 items-center gap-1.5">
                <code className="min-w-0 flex-1 truncate rounded-md border border-rule bg-surface px-2.5 py-1.5 font-mono text-[11px] text-ink" title={setupCommand}>{setupCommand}</code>
                <IconButton label="Copy command" className="h-8 w-8 shrink-0" onClick={copySetup}>
                  <Copy className="h-3.5 w-3.5" />
                </IconButton>
              </div>
            </div>
            <div className="flex items-center gap-2 border-t border-rule px-4 py-3">
              <Button size="sm" variant="outline" disabled={cloudQuery.isFetching} onClick={() => cloudQuery.refetch()}>
                <RefreshCw className={cn("h-3.5 w-3.5", cloudQuery.isFetching && "animate-spin")} aria-hidden="true" /> Retry
              </Button>
            </div>
          </>
        ) : (
          <>
            <div className="grid grid-cols-1 divide-y divide-rule md:grid-cols-2 md:divide-x md:divide-y-0">
              <div className="min-w-0 p-4">
                <div className="flex items-center gap-2">
                  <Cloud className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
                  <h2 className="text-[13px] font-semibold text-ink">Remote library</h2>
                  <span className="ml-auto truncate text-[11px] text-muted">{remoteKind(cloud.remote)}</span>
                </div>
                <div className="mt-3 flex items-baseline justify-between gap-3 border-b border-rule pb-2.5">
                  <span className="text-xs text-muted">Sessions in remote</span>
                  <span className="font-mono text-base font-semibold leading-6 tabular text-ink">{compact.format(cloud.remoteSessions)}</span>
                </div>
                <dl className="mt-3 space-y-1.5">
                  <SummaryRow label="Generation"><span className="font-mono tabular">#{cloud.generation}</span></SummaryRow>
                </dl>
              </div>
              <div className="min-w-0 p-4">
                <div className="flex items-center gap-2">
                  <HardDrive className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
                  <h2 className="text-[13px] font-semibold text-ink">This device</h2>
                  <span className="ml-auto text-[11px] text-muted">local archive</span>
                  {local.isError ? <Badge variant="danger">Unavailable</Badge> : null}
                </div>
                <div className="mt-3 flex items-baseline justify-between gap-3 border-b border-rule pb-2.5">
                  <span className="text-xs text-muted">Local sessions</span>
                  <span className="flex items-baseline gap-2">
                    {local.isLoading ? (
                      <Skeleton className="h-6 w-16" />
                    ) : (
                      <span className="font-mono text-base font-semibold leading-6 tabular text-ink">{local.isError ? "—" : compact.format(summary.sessions)}</span>
                    )}
                    {local.isLoading ? <Skeleton className="h-3 w-12" /> : <span className="font-mono text-[11px] tabular text-muted">{local.isError ? "—" : formatBytes(summary.bytes)}</span>}
                  </span>
                </div>
                <div className="mt-3">
                  <div className="flex items-center justify-between gap-3 text-[11px]">
                    <span className="text-muted">In cloud</span>
                    <span className="font-mono tabular text-ink">{localInCloud} / {cloud.localSessions}</span>
                  </div>
                  <div className="mt-1.5 h-1.5 overflow-hidden rounded-sm bg-surface">
                    <div className="h-full rounded-sm bg-ink/70" style={{ width: `${coverage}%` }} />
                  </div>
                </div>
              </div>
            </div>
            <div className="flex items-center gap-2 border-t border-rule px-4 py-3">
              <Button variant="primary" size="sm" disabled={busy} onClick={() => sync.mutate()}>
                <RefreshCw className={cn("h-3.5 w-3.5", busy && "animate-spin")} aria-hidden="true" />
                {sync.isPending ? "Syncing…" : "Sync now"}
              </Button>
            </div>
          </>
        )}
      </Panel>

      {cloudQuery.isError ? null : cloudQuery.isLoading ? (
        <LoadingPanels />
      ) : !cloud ? null : (
        <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1.4fr)_minmax(320px,.6fr)]">
          <Panel className="flex flex-col">
            <PanelHeader
              icon={ArrowLeftRight}
              title="Queue"
              actions={
                <div className="flex items-center gap-1.5">
                  <Badge variant={cloud.changed.length ? "warning" : "default"}>
                    <AlertTriangle className="h-3 w-3" aria-hidden="true" /><span className="tabular">{cloud.changed.length}</span><span className="sr-only">changed</span>
                  </Badge>
                  <Badge variant={cloud.missing.length ? "danger" : "default"}>
                    <CloudOff className="h-3 w-3" aria-hidden="true" /><span className="tabular">{cloud.missing.length}</span><span className="sr-only">missing</span>
                  </Badge>
                  <Badge>
                    <CloudDownload className="h-3 w-3" aria-hidden="true" /><span className="tabular">{cloudOnly}</span><span className="sr-only">cloud only</span>
                  </Badge>
                </div>
              }
            />
            {issues.length === 0 && cloudOnly === 0 ? (
              <div className="flex flex-1 flex-col items-center justify-center gap-1.5 px-6 py-10 text-center" role="status">
                <CheckCircle2 className="h-5 w-5 text-muted" aria-hidden="true" />
                <p className="mt-1 text-[13px] font-medium text-ink">No pending changes</p>
                <p className="text-xs text-muted">Local and cloud match at generation {cloud.generation}.</p>
              </div>
            ) : (
              <div className="scroll-pane max-h-[340px] overflow-auto">
                <div className="divide-y divide-rule">
                  {cloudOnly > 0 ? (
                    <div className="flex items-start gap-2.5 px-4 py-3">
                      <CloudDownload className="mt-0.5 h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
                      <div className="min-w-0 flex-1">
                        <div className="text-[13px] font-medium text-ink">Cloud only</div>
                        <div className="mt-0.5 text-[11px] text-muted">{cloudOnly} {cloudOnly === 1 ? "session" : "sessions"} available only in the cloud</div>
                      </div>
                      <span className="font-mono text-[11px] tabular text-muted">{cloudOnly}</span>
                    </div>
                  ) : null}
                  {issues.map((issue) => (
                    <div key={`${issue.kind}-${issue.id}`} className="flex items-start gap-2.5 px-4 py-3">
                      {issue.kind === "changed" ? (
                        <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-warn" aria-hidden="true" />
                      ) : (
                        <CloudOff className="mt-0.5 h-3.5 w-3.5 shrink-0 text-danger" aria-hidden="true" />
                      )}
                      <div className="min-w-0 flex-1">
                        {issue.session ? (
                          <Link href={`/sessions/${encodeURIComponent(issue.session.id)}`} className="block truncate text-[13px] font-medium text-ink hover:underline" title={issue.session.title}>{issue.session.title}</Link>
                        ) : (
                          <div className="truncate text-[13px] font-medium text-ink" title={issue.id}>{issue.id}</div>
                        )}
                        <div className="mt-0.5 truncate font-mono text-[11px] text-muted">{issue.session?.callNumber ?? issue.id}{issue.session ? `, ${issue.session.provider}` : ""}</div>
                      </div>
                      <Badge variant={issue.kind === "changed" ? "warning" : "danger"}>{issue.kind}</Badge>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </Panel>

          <Panel>
            <PanelHeader icon={LockKeyhole} title="Connection" />
            <dl className="divide-y divide-rule">
              <ConnectionRow label="Remote">
                <span className="flex items-start justify-between gap-2">
                  <span className="min-w-0 break-all">{cloud.remote ?? "—"}</span>
                  <IconButton label="Copy remote path" className="h-7 w-7 shrink-0" onClick={copyRemote}>
                    <Copy className="h-3.5 w-3.5" />
                  </IconButton>
                </span>
              </ConnectionRow>
              <ConnectionRow label="Device">{cloud.deviceId ?? "—"}</ConnectionRow>
              <ConnectionRow label="Created">{dateLabel(cloud.createdAt)}</ConnectionRow>
              <ConnectionRow label="Cipher">AES-256-GCM</ConnectionRow>
              <ConnectionRow label="Content">{formatBytes(cloud.logicalBytes ?? 0)}</ConnectionRow>
              <ConnectionRow label="Chunks">{formatBytes(cloud.storedBytes ?? 0)} in {cloud.uniqueChunks ?? 0} chunks</ConnectionRow>
            </dl>
          </Panel>
        </div>
      )}
    </div>
  );
}
