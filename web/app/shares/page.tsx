"use client";

import Link from "next/link";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { KeyRound, RefreshCw, Share2, ShieldCheck, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { fetchJson, formatBytes } from "@/lib/utils";
import type { Capability } from "@/lib/types";

export default function SharesPage() {
  const queryClient = useQueryClient();
  const { data, isLoading, isError, refetch } = useQuery<{ capabilities: Capability[] }>({
    queryKey: ["shares"],
    queryFn: () => fetchJson<{ capabilities: Capability[] }>("/api/shares"),
  });
  const revoke = useMutation({
    mutationFn: async (id: string) => {
      const response = await fetch("/api/shares", {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ id }),
      });
      if (!response.ok) throw new Error("Revoke failed");
    },
    onSuccess: () => {
      toast.success("Revoked");
      queryClient.invalidateQueries({ queryKey: ["shares"] });
    },
    onError: () => toast.error("Revoke failed"),
  });

  const capabilities = data?.capabilities ?? [];
  const active = capabilities.filter((capability) => capability.status === "active").length;
  const expiring = capabilities.filter((capability) => capability.status === "expiring").length;
  const expired = capabilities.filter((capability) => capability.status === "expired").length;
  const outgoing = capabilities.filter((capability) => capability.direction === "outgoing").length;
  const incoming = capabilities.length - outgoing;
  const totalBytes = capabilities.reduce(
    (sum, capability) => sum + (capability.size_bytes ?? 0),
    0,
  );

  return (
    <div className="border border-rule bg-card">
      <div className="flex h-11 items-center justify-between border-b border-rule px-3">
        <div className="flex items-center gap-2"><Share2 className="h-4 w-4 text-muted" /><h2 className="text-xs font-semibold">Capabilities</h2></div>
        <span className="rounded-sm border border-rule px-1.5 py-0.5 font-mono text-[10px] text-muted">{capabilities.length}</span>
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-b border-rule px-3 py-2 text-[10px] text-muted">
        <span><span className="font-mono tabular text-ink">{active}</span> active</span>
        <span><span className="font-mono tabular text-ink">{expiring}</span> expiring</span>
        <span><span className="font-mono tabular text-ink">{expired}</span> expired</span>
        <span><span className="font-mono tabular text-ink">{outgoing}</span> outgoing</span>
        <span><span className="font-mono tabular text-ink">{incoming}</span> incoming</span>
        {totalBytes > 0 ? (
          <span><span className="font-mono tabular text-ink">{formatBytes(totalBytes)}</span> shared</span>
        ) : null}
      </div>
      {isLoading ? <Skeleton className="m-3 h-64" /> : isError ? (
        <div className="flex h-48 flex-col items-center justify-center gap-3">
          <span className="text-xs text-muted">Could not load capabilities.</span>
          <Button size="sm" variant="outline" onClick={() => refetch()}><RefreshCw className="h-3.5 w-3.5" /> Retry</Button>
        </div>
      ) : capabilities.length === 0 ? (
        <div className="flex h-48 flex-col items-center justify-center gap-2 text-center">
          <KeyRound className="h-5 w-5 text-muted" />
          <p className="text-xs font-medium text-ink">No capabilities yet</p>
          <p className="max-w-xs text-[11px] leading-5 text-muted">Create a scoped capability from a session, or attach one from another device.</p>
          <Button asChild size="sm" className="mt-1"><Link href="/library">Browse sessions</Link></Button>
        </div>
      ) : (
        <>
          <div className="hidden grid-cols-[24px_1fr_1.2fr_1fr_.7fr_.7fr_.8fr_36px] gap-3 border-b border-rule px-3 py-2 text-[10px] text-muted md:grid">
            <span /><span>ID</span><span>Scope</span><span>Recipient</span><span>Mode</span><span>Status</span><span>Expires</span><span />
          </div>
          {capabilities.map((capability) => (
            <div key={capability.id} className="grid grid-cols-[24px_minmax(0,1fr)_36px] items-center gap-2 border-b border-rule/70 px-3 py-2.5 last:border-b-0 md:grid-cols-[24px_1fr_1.2fr_1fr_.7fr_.7fr_.8fr_36px] md:gap-3">
              <ShieldCheck className={`h-3.5 w-3.5 ${capability.status === "active" ? "text-verified" : capability.status === "expiring" ? "text-warn" : "text-muted"}`} />
              <span className="min-w-0 font-mono text-[10px]"><span className="block truncate">{capability.id}</span><span className="mt-0.5 block truncate text-muted md:hidden">{capability.scope}, {capability.direction === "outgoing" ? "outgoing" : "incoming"}</span></span>
              <span className="hidden truncate font-mono text-[10px] text-muted md:block">{capability.scope ?? "—"}</span>
              <span className="hidden truncate text-[11px] md:block">{capability.target ?? capability.name ?? "—"}</span>
              <span className="hidden text-[11px] md:block">
                {capability.transport}, {capability.direction}
                {capability.transport === "hosted" ? (capability.fixed_snapshot ? ", fixed snapshot" : ", live") : ""}
                {capability.include_attachments ? ", +attachments" : ""}
              </span>
              <span className="hidden md:block"><Badge variant={capability.status === "active" ? "verified" : capability.status === "expiring" ? "warning" : "default"}>{capability.status}</Badge></span>
              <span className="hidden font-mono text-[10px] md:block">{capability.expires_at ?? "—"}</span>
              <Button size="icon" variant="outline" aria-label={capability.direction === "incoming" ? "Detach" : "Revoke"} disabled={capability.transport === "peer"} title={capability.transport === "peer" ? "Manage peer shares with sivtr share grants" : undefined} onClick={() => revoke.mutate(capability.id)}><Trash2 className="h-3.5 w-3.5" /></Button>
            </div>
          ))}
        </>
      )}
    </div>
  );
}
