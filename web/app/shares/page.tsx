"use client";

import Link from "next/link";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { KeyRound, RefreshCw, Share2, ShieldCheck, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { fetchJson } from "@/lib/utils";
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

  return (
    <div className="border border-rule bg-card">
      <div className="flex h-11 items-center justify-between border-b border-rule px-3">
        <Share2 className="h-4 w-4 text-muted" />
        <span className="rounded-sm border border-rule px-1.5 py-0.5 font-mono text-[10px] text-muted">{data?.capabilities.length ?? 0}</span>
      </div>
      {isLoading ? <Skeleton className="m-3 h-64" /> : isError ? (
        <div className="flex h-48 flex-col items-center justify-center gap-3">
          <span className="text-xs text-muted">Could not load capabilities.</span>
          <Button size="sm" variant="outline" onClick={() => refetch()}><RefreshCw className="h-3.5 w-3.5" /> Retry</Button>
        </div>
      ) : data?.capabilities.length === 0 ? (
        <div className="flex h-48 flex-col items-center justify-center gap-2 text-center">
          <KeyRound className="h-5 w-5 text-muted" />
          <p className="text-xs font-medium text-ink">No capabilities yet</p>
          <p className="max-w-xs text-[11px] leading-5 text-muted">Create a scoped capability from a session, or attach one from another device.</p>
          <Button asChild size="sm" className="mt-1"><Link href="/library">Browse sessions</Link></Button>
        </div>
      ) : (
        <>
          <div className="hidden grid-cols-[24px_1fr_1.2fr_1fr_.7fr_.8fr_36px] gap-3 border-b border-rule px-3 py-2 font-mono text-[10px] uppercase tracking-[0.08em] text-muted md:grid">
            <span /><span>ID</span><span>Scope</span><span>Recipient</span><span>Mode</span><span>Expires</span><span />
          </div>
          {data?.capabilities.map((capability) => (
            <div key={capability.id} className="grid grid-cols-[24px_minmax(0,1fr)_36px] items-center gap-2 border-b border-rule/70 px-3 py-2.5 last:border-b-0 md:grid-cols-[24px_1fr_1.2fr_1fr_.7fr_.8fr_36px] md:gap-3">
              <ShieldCheck className="h-3.5 w-3.5 text-verified" />
              <span className="min-w-0 font-mono text-[10px]"><span className="block truncate">{capability.id}</span><span className="mt-0.5 block truncate text-muted md:hidden">{capability.scope} · {capability.direction === "outgoing" ? "out" : "in"}</span></span>
              <span className="hidden truncate font-mono text-[10px] text-muted md:block">{capability.scope}</span>
              <span className="hidden truncate text-[11px] md:block">{capability.recipient}</span>
              <span className="hidden text-[11px] md:block">{capability.permission} · {capability.direction === "outgoing" ? "out" : "in"}</span>
              <span className="hidden font-mono text-[10px] md:block">{capability.expiresAt ?? "—"}</span>
              <Button size="icon" variant="outline" aria-label="Revoke" disabled={capability.status === "revoked"} onClick={() => revoke.mutate(capability.id)}><Trash2 className="h-3.5 w-3.5" /></Button>
            </div>
          ))}
        </>
      )}
    </div>
  );
}
