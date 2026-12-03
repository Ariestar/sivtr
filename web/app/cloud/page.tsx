"use client";

import Link from "next/link";
import { useMemo, type ReactNode } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
import {
  AlertTriangle,
  ArrowLeftRight,
  CalendarClock,
  Check,
  CheckCircle2,
  Cloud,
  CloudDownload,
  CloudOff,
  Copy,
  GitBranch,
  HardDrive,
  KeyRound,
  LockKeyhole,
  RefreshCw,
  ShieldCheck,
  type LucideIcon,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { IconButton } from "@/components/ui/icon-button";
import { Skeleton } from "@/components/ui/skeleton";
import { fetchJson, formatBytes } from "@/lib/utils";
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

function SyncPill({ loading, error, connected, pending, syncing }: {
  loading: boolean;
  error: boolean;
  connected: boolean;
  pending: number;
  syncing: boolean;
}) {
  if (loading) return <Badge><RefreshCw className="h-3 w-3 animate-spin" /> checking</Badge>;
  if (error) return <Badge variant="danger"><CloudOff className="h-3 w-3" /> unavailable</Badge>;
  if (!connected) return <Badge><CloudOff className="h-3 w-3" /> offline</Badge>;
  if (syncing) return <Badge><RefreshCw className="h-3 w-3 animate-spin" /> syncing</Badge>;
  if (pending > 0) return <Badge variant="warning"><AlertTriangle className="h-3 w-3" /><span className="tabular">{pending}</span><span className="sr-only">pending changes</span></Badge>;
  return <Badge variant="verified"><Check className="h-3 w-3" /> synced</Badge>;
}

function Detail({ Icon, label, value, action }: {
  Icon: LucideIcon;
  label: string;
  value: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-start gap-2 px-3 py-2.5">
      <Icon className="mt-0.5 h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <div className="text-[10px] text-muted">{label}</div>
        <div className="mt-0.5 break-all font-mono text-[10px] text-ink">{value}</div>
      </div>
      {action}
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
    <div className="space-y-3">
      <section className="border border-rule bg-card">
        <div className="grid grid-cols-1 lg:grid-cols-[minmax(0,1.1fr)_180px_minmax(0,1fr)]">
          <div className="flex min-w-0 flex-col justify-between gap-6 p-4">
            <div className="flex min-w-0 items-center gap-2.5">
              <span className="grid h-9 w-9 shrink-0 place-items-center rounded-full border border-rule text-muted"><Cloud className="h-4 w-4" aria-hidden="true" /></span>
              <div className="min-w-0">
                <div className="text-xs font-semibold">Cloud</div>
                <div className="truncate text-[10px] text-muted">{cloudQuery.isLoading ? "checking remote" : cloudQuery.isError ? "status unavailable" : remoteKind(cloud?.remote)}</div>
              </div>
            </div>
            <div className="flex items-end gap-2">
              {cloudQuery.isLoading ? <Skeleton className="h-8 w-16" /> : <span className="font-mono text-3xl font-semibold leading-none tabular text-ink">{cloud ? compact.format(cloud.remoteSessions) : "—"}</span>}
              <span className="pb-0.5 text-[10px] text-muted">sessions</span>
            </div>
          </div>

          <div className="relative flex flex-col items-center justify-center gap-2 border-y border-rule px-3 py-4 lg:border-x lg:border-y-0">
            <div className="relative flex w-full items-center justify-center">
              <div className="absolute inset-x-0 top-1/2 border-t border-dashed border-rule" />
              <span className="relative bg-paper px-2 text-muted"><ArrowLeftRight className="h-4 w-4" aria-hidden="true" /></span>
            </div>
            <SyncPill loading={cloudQuery.isLoading} error={cloudQuery.isError} connected={Boolean(cloud)} pending={issuesPending} syncing={sync.isPending} />
            {cloudQuery.isLoading ? null : cloud ? (
              <Button size="sm" variant="outline" disabled={busy} onClick={() => sync.mutate()}>
                <RefreshCw className={`h-3.5 w-3.5 ${busy ? "animate-spin" : ""}`} /> Sync now
              </Button>
            ) : (
              <Button size="sm" variant="outline" disabled={cloudQuery.isFetching} onClick={() => cloudQuery.refetch()}>
                <RefreshCw className={`h-3.5 w-3.5 ${cloudQuery.isFetching ? "animate-spin" : ""}`} /> Retry
              </Button>
            )}
          </div>

          <div className="flex min-w-0 flex-col justify-between gap-6 p-4">
            <div className="flex items-center gap-2.5">
              <span className="grid h-9 w-9 shrink-0 place-items-center rounded-full border border-rule text-muted"><HardDrive className="h-4 w-4" aria-hidden="true" /></span>
              <div>
                <div className="text-xs font-semibold">This device</div>
                <div className="text-[10px] text-muted">local archive</div>
              </div>
              {local.isError ? <Badge variant="danger" className="ml-auto">unavailable</Badge> : null}
            </div>
            <div className="flex items-end justify-between gap-3">
              <div className="flex items-end gap-2">
                {local.isLoading ? <Skeleton className="h-8 w-16" /> : <span className="font-mono text-3xl font-semibold leading-none tabular text-ink">{local.isError ? "—" : compact.format(summary.sessions)}</span>}
                <span className="pb-0.5 text-[10px] text-muted">sessions</span>
              </div>
              {local.isLoading ? <Skeleton className="mb-1 h-3 w-14" /> : <span className="pb-1 font-mono text-[10px] text-muted">{local.isError ? "—" : formatBytes(summary.bytes)}</span>}
            </div>
          </div>
        </div>
      </section>

      {cloudQuery.isError ? (
        <section className="flex items-center justify-between border border-rule bg-card px-3 py-2.5">
          <div className="flex items-center gap-2 text-xs text-muted"><AlertTriangle className="h-4 w-4 text-danger" /> cloud status unavailable</div>
          <IconButton label="Retry" onClick={() => cloudQuery.refetch()}><RefreshCw className="h-3.5 w-3.5" /></IconButton>
        </section>
      ) : cloudQuery.isLoading ? (
        <div className="grid grid-cols-1 gap-3 xl:grid-cols-[minmax(0,1.4fr)_minmax(320px,.6fr)]">
          <section className="flex flex-col border border-rule bg-card">
            <div className="flex h-10 items-center justify-between border-b border-rule px-3">
              <div className="flex items-center gap-2"><ArrowLeftRight className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Queue</h2></div>
              <div className="flex gap-1"><Skeleton className="h-4 w-9" /><Skeleton className="h-4 w-9" /></div>
            </div>
            <div className="flex-1 space-y-2 p-3"><Skeleton className="h-10 w-full" /><Skeleton className="h-10 w-full" /><Skeleton className="h-10 w-full" /><Skeleton className="h-10 w-full" /></div>
          </section>
          <section className="border border-rule bg-card">
            <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><LockKeyhole className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Connection</h2></div>
            {[0, 1, 2, 3, 4].map((row) => (
              <div key={row} className="border-t border-rule px-3 py-2.5">
                <Skeleton className="h-2.5 w-16" />
                <Skeleton className="mt-1.5 h-3 w-32" />
              </div>
            ))}
          </section>
        </div>
      ) : !cloud ? (
        <section className="border border-rule bg-card">
          <div className="flex h-10 items-center justify-between border-b border-rule px-3">
            <div className="flex items-center gap-2"><CloudOff className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Connect</h2></div>
            <Badge>offline</Badge>
          </div>
          <div className="flex flex-col gap-3 p-3 sm:flex-row sm:items-center sm:justify-between">
            <div className="flex min-w-0 items-center gap-3">
              <span className="grid h-10 w-10 shrink-0 place-items-center rounded-full border border-dashed border-rule text-muted"><CloudOff className="h-4 w-4" /></span>
              <div><div className="text-xs font-medium">No remote</div><div className="text-[10px] text-muted">Initialize an encrypted library</div></div>
            </div>
            <div className="flex min-w-0 items-center gap-1">
              <code className="truncate rounded-sm border border-rule bg-surface px-2 py-1 font-mono text-[10px] text-ink">{setupCommand}</code>
              <IconButton label="Copy command" onClick={copySetup}><Copy className="h-3.5 w-3.5" /></IconButton>
            </div>
          </div>
        </section>
      ) : (
        <div className="grid grid-cols-1 gap-3 xl:grid-cols-[minmax(0,1.4fr)_minmax(320px,.6fr)]">
          <section className="flex flex-col border border-rule bg-card">
            <div className="flex h-10 items-center justify-between border-b border-rule px-3">
              <div className="flex items-center gap-2"><ArrowLeftRight className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Queue</h2></div>
              <div className="flex items-center gap-1">
                <Badge variant={cloud.changed.length ? "warning" : "default"}><AlertTriangle className="h-3 w-3" /><span className="tabular">{cloud.changed.length}</span><span className="sr-only">changed</span></Badge>
                <Badge variant={cloud.missing.length ? "danger" : "default"}><CloudOff className="h-3 w-3" /><span className="tabular">{cloud.missing.length}</span><span className="sr-only">missing</span></Badge>
                <Badge><CloudDownload className="h-3 w-3" /><span className="tabular">{cloudOnly}</span><span className="sr-only">cloud only</span></Badge>
              </div>
            </div>
            {issues.length === 0 && cloudOnly === 0 ? (
              <div className="relative flex min-h-[160px] flex-1 flex-col gap-2 items-center justify-center" role="status">
                <div className="absolute inset-x-12 top-1/2 border-t border-dashed border-rule/70" />
                <Cloud className="absolute left-10 top-1/2 h-4 w-4 -translate-y-1/2 text-muted/30" aria-hidden="true" />
                <HardDrive className="absolute right-10 top-1/2 h-4 w-4 -translate-y-1/2 text-muted/30" aria-hidden="true" />
                <span className="relative grid h-10 w-10 place-items-center rounded-full border border-rule bg-paper text-muted"><CheckCircle2 className="h-5 w-5" aria-hidden="true" /></span>
                <div className="relative mt-2 text-center">
                  <p className="text-xs font-medium text-ink">No pending changes</p>
                  <p className="mt-0.5 text-[10px] text-muted">Local and cloud match at generation {cloud.generation}.</p>
                </div>
              </div>
            ) : (
              <div className="max-h-[280px] overflow-auto scroll-pane">
                {cloudOnly > 0 ? (
                  <div className="flex items-start gap-2 border-b border-rule/70 px-3 py-2.5">
                    <CloudDownload className="mt-0.5 h-3.5 w-3.5 shrink-0 text-muted" />
                    <div className="min-w-0 flex-1">
                      <div className="text-xs text-ink">Cloud only</div>
                      <div className="mt-0.5 text-[10px] text-muted">{cloudOnly} sessions available only in the cloud</div>
                    </div>
                    <span className="font-mono text-[10px] tabular text-muted">{cloudOnly}</span>
                  </div>
                ) : null}
                {issues.map((issue) => (
                  <div key={`${issue.kind}-${issue.id}`} className="flex items-start gap-2 border-b border-rule/70 px-3 py-2.5 last:border-b-0">
                    {issue.kind === "changed" ? <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-warn" /> : <CloudOff className="mt-0.5 h-3.5 w-3.5 shrink-0 text-danger" />}
                    <div className="min-w-0 flex-1">
                      {issue.session ? (
                        <Link href={`/sessions/${encodeURIComponent(issue.session.id)}`} className="block truncate text-xs text-ink hover:underline">{issue.session.title}</Link>
                      ) : (
                        <div className="truncate text-xs text-ink">{issue.id}</div>
                      )}
                      <div className="mt-0.5 truncate font-mono text-[10px] text-muted">{issue.session?.callNumber ?? issue.id}{issue.session ? `, ${issue.session.provider}` : ""}</div>
                    </div>
                    <span className="font-mono text-[10px] text-muted">{issue.kind}</span>
                  </div>
                ))}
              </div>
            )}
          </section>

          <section className="border border-rule bg-card">
            <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><LockKeyhole className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Connection</h2></div>
            <Detail Icon={Cloud} label="Remote" value={cloud.remote ?? "—"} action={<IconButton label="Copy remote path" onClick={copyRemote}><Copy className="h-3.5 w-3.5" /></IconButton>} />
            <div className="border-t border-rule"><Detail Icon={GitBranch} label="Generation" value={`#${cloud.generation}`} /></div>
            <div className="border-t border-rule"><Detail Icon={KeyRound} label="Device" value={cloud.deviceId ?? "—"} /></div>
            <div className="border-t border-rule"><Detail Icon={CalendarClock} label="Created" value={dateLabel(cloud.createdAt)} /></div>
            <div className="border-t border-rule"><Detail Icon={ShieldCheck} label="Cipher" value="AES-256-GCM" /></div>
            <div className="border-t border-rule px-3 py-2.5">
              <div className="flex items-center justify-between text-[10px]"><span className="text-muted">Coverage</span><span className="font-mono tabular text-ink">{localInCloud} / {cloud.localSessions}</span></div>
              <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-surface"><div className="h-full rounded-full bg-ink/70" style={{ width: `${coverage}%` }} /></div>
            </div>
            <div className="border-t border-rule"><Detail Icon={HardDrive} label="Content" value={formatBytes(cloud.logicalBytes ?? 0)} /></div>
            <div className="border-t border-rule"><Detail Icon={CloudDownload} label="Chunks" value={`${formatBytes(cloud.storedBytes ?? 0)} in ${cloud.uniqueChunks ?? 0} chunks`} /></div>
          </section>
        </div>
      )}

    </div>
  );
}
