import Link from "next/link";
import { Cloud, RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Panel, PanelHeader } from "@/components/ui/panel";
import { Skeleton } from "@/components/ui/skeleton";
import { getCloudEnrichment } from "@/lib/sivtr";

export async function SyncPanel() {
  const enrichment = await getCloudEnrichment();
  const cloud = enrichment.status;
  const badge = !enrichment.available
    ? { variant: "warning" as const, label: "Unavailable" }
    : !cloud
      ? { variant: "default" as const, label: "Offline" }
      : cloud.changed.length + cloud.missing.length > 0
        ? { variant: "warning" as const, label: `${cloud.changed.length + cloud.missing.length} pending` }
        : { variant: "verified" as const, label: "Clean" };

  return (
    <Panel>
      <PanelHeader icon={Cloud} title="Sync" actions={<Badge variant={badge.variant}>{badge.label}</Badge>} />
      <div className="divide-y divide-rule">
        <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-xs"><span className="text-muted">Remote</span><span className="truncate font-mono text-[11px] text-ink">{cloud?.remote?.split("/").filter(Boolean).slice(-1)[0] ?? "—"}</span></div>
        <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-xs"><span className="text-muted">Generation</span><span className="font-mono text-[11px] tabular text-ink">{cloud?.generation ?? "—"}</span></div>
        <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-xs"><span className="text-muted">Changed</span><span className="font-mono text-[11px] tabular text-ink">{cloud?.changed.length ?? 0}</span></div>
        <div className="flex items-center justify-between gap-3 px-4 py-2.5 text-xs"><span className="text-muted">Missing</span><span className="font-mono text-[11px] tabular text-ink">{cloud?.missing.length ?? 0}</span></div>
      </div>
      <div className="border-t border-rule p-3">
        <Button asChild variant="outline" className="w-full">
          <Link href="/cloud"><RefreshCw className="h-3.5 w-3.5" aria-hidden="true" /> Open cloud</Link>
        </Button>
      </div>
    </Panel>
  );
}

export function SyncPanelFallback() {
  return (
    <Panel>
      <PanelHeader icon={Cloud} title="Sync" actions={<Skeleton className="h-4 w-16" />} />
      <div className="space-y-2.5 p-4">
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-full" />
      </div>
      <div className="border-t border-rule p-3"><Skeleton className="h-8 w-full" /></div>
    </Panel>
  );
}
