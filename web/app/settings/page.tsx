"use client";

import { useQuery } from "@tanstack/react-query";
import { Cloud, Database, FileStack, FolderGit2, HardDrive, KeyRound, Layers3, ShieldCheck } from "lucide-react";
import { fetchJson, formatBytes } from "@/lib/utils";
import { Skeleton } from "@/components/ui/skeleton";
import type { CloudStatus, LibraryStats } from "@/lib/types";

type SystemInfo = {
  home: string;
  archiveDb: string;
  archiveBytes: number;
  configPath: string;
  cloudConfigPath: string;
  hasConfig: boolean;
  hasCloud: boolean;
  stats: LibraryStats;
};

function Detail({ Icon, label, value }: { Icon: typeof Cloud; label: string; value: string }) {
  return (
    <div className="grid grid-cols-[24px_88px_minmax(0,1fr)] items-start gap-2 px-3 py-2.5">
      <Icon className="mt-0.5 h-3.5 w-3.5 text-muted" aria-hidden="true" />
      <span className="font-mono text-[9px] uppercase tracking-[0.08em] text-muted">{label}</span>
      <span className="break-all font-mono text-[10px] text-ink">{value}</span>
    </div>
  );
}

export default function SettingsPage() {
  const system = useQuery<SystemInfo>({
    queryKey: ["system"],
    queryFn: () => fetchJson<SystemInfo>("/api/system"),
    staleTime: 60_000,
  });
  const cloud = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
    staleTime: 60_000,
  });
  const info = system.data;
  const status = cloud.data?.cloudStatus ?? null;
  const remote = cloud.isLoading ? "checking…" : cloud.isError ? "unavailable" : status?.remote ?? "not configured";
  const stats = info?.stats;

  return (
    <div className="max-w-4xl space-y-3">
      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><HardDrive className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Storage</h2></div>
        {system.isLoading ? <div className="space-y-2 p-3"><Skeleton className="h-3 w-full" /><Skeleton className="h-3 w-full" /></div> : (
          <div className="divide-y divide-rule">
            <Detail Icon={Database} label="Archive" value={info?.archiveDb ?? "—"} />
            <Detail Icon={HardDrive} label="Size" value={info ? formatBytes(info.archiveBytes) : "—"} />
            <Detail Icon={FileStack} label="Records" value={stats ? String(stats.records) : "—"} />
            <Detail Icon={FolderGit2} label="Workspaces" value={stats ? String(stats.workspaces) : "—"} />
            <Detail Icon={Layers3} label="Providers" value={stats ? String(stats.providers.length) : "—"} />
          </div>
        )}
        {system.isError ? <div className="border-t border-rule px-3 py-2 text-xs text-muted">Storage information unavailable.</div> : null}
      </section>

      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><KeyRound className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Runtime</h2></div>
        <div className="divide-y divide-rule">
          <Detail Icon={HardDrive} label="Home" value={info?.home ?? "—"} />
          <Detail Icon={Database} label="Config" value={info?.hasConfig ? info.configPath : "not created"} />
          <Detail Icon={ShieldCheck} label="Decrypt" value="server" />
          <Detail Icon={KeyRound} label="Key" value="managed" />
        </div>
      </section>

      <section className="border border-rule bg-card">
        <div className="flex h-10 items-center gap-2 border-b border-rule px-3"><Cloud className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Cloud</h2></div>
        <div className="divide-y divide-rule">
          <Detail Icon={Cloud} label="Remote" value={remote} />
          <Detail Icon={Database} label="Config" value={info?.hasCloud ? info.cloudConfigPath : "not created"} />
          <Detail Icon={Layers3} label="Generation" value={status ? `#${status.generation}` : "—"} />
          <Detail Icon={KeyRound} label="Device" value={status?.deviceId ?? "—"} />
        </div>
      </section>
    </div>
  );
}
