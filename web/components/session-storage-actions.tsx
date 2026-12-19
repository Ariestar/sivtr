"use client";

import { useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "next/navigation";
import { HardDriveDownload } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { fetchJson } from "@/lib/utils";

export function SessionStorageActions({ provider, sessionId }: { provider: string; sessionId: string }) {
  const queryClient = useQueryClient();
  const router = useRouter();
  const [confirmOpen, setConfirmOpen] = useState(false);
  const offload = useMutation({
    mutationFn: () => fetchJson<{ output: { offloaded?: { size_bytes?: number } } }>("/api/session/offload", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ provider, sessionId }),
    }),
    onSuccess: (data) => {
      const freed = data.output?.offloaded?.size_bytes ?? 0;
      setConfirmOpen(false);
      toast.success(`Removed from local archive${freed ? ` (${Math.round(freed / 1024)} KB)` : ""}`);
      queryClient.invalidateQueries();
      router.push("/library");
      router.refresh();
    },
    onError: (error) => {
      setConfirmOpen(false);
      toast.error(error instanceof Error ? error.message : "Offload failed");
    },
  });

  return (
    <div>
      <p className="text-xs leading-5 text-muted">
        Remove this session from the local archive to free space. The native agent file and the encrypted cloud copy stay.
      </p>
      <Button
        size="sm"
        variant="outline"
        className="mt-3 border-danger/40 text-danger hover:bg-danger/5"
        disabled={offload.isPending}
        onClick={() => setConfirmOpen(true)}
      >
        <HardDriveDownload className="h-3.5 w-3.5" aria-hidden="true" /> Remove local copy
      </Button>
      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        title="Remove local copy?"
        description="This removes the session from the local archive. The native agent file and the encrypted cloud copy stay."
        confirmLabel="Remove local copy"
        pendingLabel="Removing…"
        destructive
        pending={offload.isPending}
        onConfirm={() => offload.mutate()}
      />
    </div>
  );
}
