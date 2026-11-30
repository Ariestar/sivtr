import Link from "next/link";
import { Cloud, RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { getCloudEnrichment } from "@/lib/sivtr";

export async function SyncPanel() {
  const enrichment = await getCloudEnrichment();
  const cloud = enrichment.status;
  const badge = !enrichment.available
    ? { variant: "warning" as const, label: "UNAVAILABLE" }
    : !cloud
      ? { variant: "default" as const, label: "OFFLINE" }
      : cloud.changed.length + cloud.missing.length > 0
        ? { variant: "warning" as const, label: `${cloud.changed.length + cloud.missing.length} ISSUES` }
        : { variant: "verified" as const, label: "CLEAN" };

  return (
    <section className="border border-rule bg-card">
      <div className="flex h-10 items-center justify-between border-b border-rule px-3">
        <div className="flex items-center gap-2"><Cloud className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Sync</h2></div>
        <Badge variant={badge.variant}>{badge.label}</Badge>
      </div>
      <div className="divide-y divide-rule">
        <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Remote</span><span className="truncate font-mono">{cloud?.remote?.split("/").filter(Boolean).slice(-1)[0] ?? "—"}</span></div>
        <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Generation</span><span className="font-mono">{cloud?.generation ?? "—"}</span></div>
        <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Changed</span><span className="font-mono">{cloud?.changed.length ?? 0}</span></div>
        <div className="flex items-center justify-between px-3 py-2.5 text-[11px]"><span className="text-muted">Missing</span><span className="font-mono">{cloud?.missing.length ?? 0}</span></div>
      </div>
      <div className="p-2"><Button asChild variant="outline" className="w-full"><Link href="/cloud"><RefreshCw className="h-3.5 w-3.5" /> Open cloud</Link></Button></div>
    </section>
  );
}

export function SyncPanelFallback() {
  return (
    <section className="border border-rule bg-card">
      <div className="flex h-10 items-center justify-between border-b border-rule px-3">
        <div className="flex items-center gap-2"><Cloud className="h-3.5 w-3.5 text-muted" /><h2 className="text-xs font-semibold">Sync</h2></div>
        <Skeleton className="h-4 w-16" />
      </div>
      <div className="space-y-2 p-3">
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-full" />
      </div>
      <div className="p-2"><Skeleton className="h-8 w-full" /></div>
    </section>
  );
}
