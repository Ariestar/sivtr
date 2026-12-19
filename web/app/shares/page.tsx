"use client";

import Link from "next/link";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { RefreshCw, Share2, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { Skeleton } from "@/components/ui/skeleton";
import { fetchJson, formatBytes } from "@/lib/utils";
import type { Capability } from "@/lib/types";

const rowColumns =
  "md:grid-cols-[20px_minmax(0,1.1fr)_minmax(0,1fr)_minmax(0,.9fr)_minmax(0,1.1fr)_84px_96px_32px]";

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
    <div className="space-y-4">
      <Panel>
        <PanelHeader
          icon={Share2}
          title="Shares"
          meta={capabilities.length > 0 ? capabilities.length : undefined}
        />
        <p className="border-b border-rule px-4 py-3 text-xs leading-5 text-muted">
          Scoped read-only share links and device transfers for sessions in this workspace. Revoking a share ends access immediately; peer shares are managed with <span className="font-mono text-[11px] text-ink">sivtr share grants</span>.
        </p>
        <div className="flex flex-wrap items-center gap-x-5 gap-y-1.5 border-b border-rule bg-surface/50 px-4 py-2.5 text-xs text-muted">
          <span><span className="font-mono text-[11px] tabular text-ink">{active}</span> active</span>
          <span><span className="font-mono text-[11px] tabular text-ink">{expiring}</span> expiring</span>
          <span><span className="font-mono text-[11px] tabular text-ink">{expired}</span> expired</span>
          <span><span className="font-mono text-[11px] tabular text-ink">{outgoing}</span> outgoing</span>
          <span><span className="font-mono text-[11px] tabular text-ink">{incoming}</span> incoming</span>
          {totalBytes > 0 ? (
            <span><span className="font-mono text-[11px] tabular text-ink">{formatBytes(totalBytes)}</span> shared</span>
          ) : null}
        </div>

        {isLoading ? (
          <div className="p-4"><Skeleton className="h-64 w-full" /></div>
        ) : isError ? (
          <EmptyState
            icon={Share2}
            title="Could not load shares"
            description="The share list could not be read from the local daemon."
            action={<Button size="sm" variant="outline" onClick={() => refetch()}><RefreshCw className="h-3.5 w-3.5" aria-hidden="true" /> Retry</Button>}
          />
        ) : capabilities.length === 0 ? (
          <EmptyState
            icon={Share2}
            title="No shares yet"
            description="Open a session and choose Create share to send a read-only link or grant a registered device access."
            action={<Button asChild size="sm" variant="primary"><Link href="/library">Browse library</Link></Button>}
          />
        ) : (
          <>
            <div className={`hidden items-center gap-3 border-b border-rule bg-card px-4 py-2 md:grid ${rowColumns}`}>
              <span />
              <span className="font-mono text-[10px] uppercase tracking-[0.04em] text-muted">ID</span>
              <span className="font-mono text-[10px] uppercase tracking-[0.04em] text-muted">Scope</span>
              <span className="font-mono text-[10px] uppercase tracking-[0.04em] text-muted">Recipient</span>
              <span className="font-mono text-[10px] uppercase tracking-[0.04em] text-muted">Mode</span>
              <span className="font-mono text-[10px] uppercase tracking-[0.04em] text-muted">Status</span>
              <span className="font-mono text-[10px] uppercase tracking-[0.04em] text-muted">Expires</span>
              <span />
            </div>
            {capabilities.map((capability) => (
              <div
                key={capability.id}
                className={`grid grid-cols-[20px_minmax(0,1fr)_32px] items-start gap-2 border-b border-rule/70 px-4 py-3 last:border-b-0 hover:bg-surface md:items-center md:gap-3 ${rowColumns}`}
              >
                <span
                  className={`mt-1 h-2 w-2 rounded-sm md:mt-0 ${capability.status === "active" ? "bg-verified" : capability.status === "expiring" ? "bg-warn" : "bg-muted/40"}`}
                  aria-hidden="true"
                />
                <span className="min-w-0">
                  <span className="block truncate font-mono text-[11px] text-ink" title={capability.id}>{capability.id}</span>
                  <span className="mt-1 flex min-w-0 items-center gap-1.5 md:hidden">
                    <Badge variant={capability.status === "active" ? "verified" : capability.status === "expiring" ? "warning" : "default"}>{capability.status}</Badge>
                    <span className="truncate font-mono text-[11px] text-muted">{capability.scope ?? "—"}, {capability.direction}</span>
                  </span>
                </span>
                <span className="hidden truncate font-mono text-[11px] text-muted md:block" title={capability.scope ?? undefined}>{capability.scope ?? "—"}</span>
                <span className="hidden truncate text-xs text-ink md:block" title={capability.target ?? capability.name ?? undefined}>{capability.target ?? capability.name ?? "—"}</span>
                <span className="hidden truncate text-[11px] text-muted md:block">
                  {capability.transport}, {capability.direction}
                  {capability.transport === "hosted" ? (capability.fixed_snapshot ? ", fixed snapshot" : ", live") : ""}
                  {capability.include_attachments ? ", +attachments" : ""}
                </span>
                <span className="hidden md:block">
                  <Badge variant={capability.status === "active" ? "verified" : capability.status === "expiring" ? "warning" : "default"}>{capability.status}</Badge>
                </span>
                <span className="hidden whitespace-nowrap font-mono text-[11px] tabular text-muted md:block" title={capability.expires_at ?? undefined}>{capability.expires_at ?? "—"}</span>
                <Button
                  size="icon"
                  variant="outline"
                  className="h-7 w-7"
                  aria-label={capability.direction === "incoming" ? "Detach" : "Revoke"}
                  disabled={capability.transport === "peer" || revoke.isPending}
                  title={capability.transport === "peer" ? "Manage peer shares with sivtr share grants" : capability.direction === "incoming" ? "Detach share" : "Revoke share"}
                  onClick={() => revoke.mutate(capability.id)}
                >
                  <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                </Button>
              </div>
            ))}
          </>
        )}
      </Panel>
    </div>
  );
}
