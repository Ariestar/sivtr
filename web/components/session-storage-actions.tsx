"use client";

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "next/navigation";
import { HardDriveDownload } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { fetchJson } from "@/lib/utils";

export function SessionStorageActions({ provider, sessionId }: { provider: string; sessionId: string }) {
  const queryClient = useQueryClient();
  const router = useRouter();
  const offload = useMutation({
    mutationFn: () => fetchJson<{ output: { offloaded?: { size_bytes?: number } } }>("/api/session/offload", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ provider, sessionId }),
    }),
    onSuccess: (data) => {
      const freed = data.output?.offloaded?.size_bytes ?? 0;
      toast.success(`Removed from local archive${freed ? ` (${Math.round(freed / 1024)} KB)` : ""}`);
      queryClient.invalidateQueries();
      router.push("/library");
      router.refresh();
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Offload failed"),
  });

  return (
    <div className="space-y-2">
      <p className="text-[11px] leading-5 text-muted">Remove this session from the local archive. The native agent file and the encrypted cloud copy stay.</p>
      <Button
        size="sm"
        variant="outline"
        disabled={offload.isPending}
        onClick={() => {
          if (window.confirm("Remove this session from the local archive? The cloud copy and native file stay.")) {
            offload.mutate();
          }
        }}
      >
        <HardDriveDownload className="h-3.5 w-3.5" /> {offload.isPending ? "Removing…" : "Free local archive"}
      </Button>
    </div>
  );
}
