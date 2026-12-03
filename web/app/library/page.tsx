import { Suspense } from "react";
import { LibraryClient } from "@/components/library-client";
import { getCloudEnrichment, getSessions } from "@/lib/sivtr";
import { Skeleton } from "@/components/ui/skeleton";

export const dynamic = "force-dynamic";

export default async function LibraryPage() {
  const [sessions, cloud] = await Promise.all([getSessions(), getCloudEnrichment()]);
  return (
    <Suspense fallback={<Skeleton className="h-[640px] w-full" />}>
      <LibraryClient initialSessions={sessions} initialCloud={cloud} />
    </Suspense>
  );
}
