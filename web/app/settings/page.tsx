"use client";

import { useQuery } from "@tanstack/react-query";
import { Cloud, Database, KeyRound, Layers3, Trash2 } from "lucide-react";
import { fetchJson } from "@/lib/utils";
import type { CloudStatus } from "@/lib/types";

export default function SettingsPage() {
  const { data, isLoading, isError } = useQuery<{ cloudStatus: CloudStatus | null }>({
    queryKey: ["cloud"],
    queryFn: () => fetchJson<{ cloudStatus: CloudStatus | null }>("/api/cloud"),
  });
  const remote = isLoading ? "Loading…" : isError ? "Unavailable" : data?.cloudStatus?.remote ?? "Not configured";
  const rows = [
    { Icon: Cloud, label: "Remote", value: remote },
    { Icon: KeyRound, label: "Key", value: "managed" },
    { Icon: Database, label: "Decrypt", value: "server" },
    { Icon: Layers3, label: "Capture", value: "cli + archive" },
    { Icon: Trash2, label: "Legacy", value: "removed" },
  ];

  return (
    <div className="max-w-3xl border border-rule bg-card">
      <div className="flex h-11 items-center border-b border-rule px-3"><Layers3 className="h-4 w-4 text-muted" /></div>
      <div className="divide-y divide-rule">
        {rows.map(({ Icon, label, value }) => (
          <div key={label} className="grid grid-cols-[28px_72px_minmax(0,1fr)] items-center gap-2 px-3 py-2.5 sm:grid-cols-[28px_120px_minmax(0,1fr)]">
            <Icon className="h-3.5 w-3.5 text-muted" />
            <span className="font-mono text-[10px] uppercase tracking-[0.08em] text-muted">{label}</span>
            <span className="break-all font-mono text-[11px] text-ink">{value}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
