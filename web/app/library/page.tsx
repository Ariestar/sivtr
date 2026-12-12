import { Suspense } from "react";
import { LibraryClient } from "@/components/library-client";
import { Skeleton } from "@/components/ui/skeleton";

export const dynamic = "force-dynamic";

export default function LibraryPage() {
  return (
    <Suspense fallback={<Skeleton className="h-[640px] w-full" />}>
      <LibraryClient />
    </Suspense>
  );
}
