"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { KeyRound, Share2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import type { Capability, Session } from "@/lib/types";

export function ShareActions({ session }: { session: Session }) {
  const queryClient = useQueryClient();
  const { data } = useQuery<{ capabilities: Capability[] }>({
    queryKey: ["shares"],
    queryFn: async () => (await fetch("/api/shares")).json(),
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
  });
  const relevant = (data?.capabilities ?? []).filter((capability) =>
    capability.scope.includes(session.id.split("/").slice(-1)[0].slice(0, 8)) ||
    capability.scope.startsWith("provider:") ||
    capability.scope === "all",
  );

  return (
    <div>
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 font-mono text-[9px] uppercase tracking-[0.08em] text-muted"><KeyRound className="h-3 w-3" /> access</div>
        <Dialog>
          <DialogTrigger asChild><Button size="sm" variant="outline">Create</Button></DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Create capability</DialogTitle>
              <DialogDescription>Scope: {session.callNumber}. Recipient gains read access only.</DialogDescription>
            </DialogHeader>
            <div className="space-y-3">
              <div className="space-y-1.5">
                <label className="text-xs font-medium" htmlFor="recipient">Recipient</label>
                <Input id="recipient" placeholder="name@device or team/space" required />
              </div>
              <div className="space-y-1.5">
                <label className="text-xs font-medium" htmlFor="expiry">Expires</label>
                <Input id="expiry" placeholder="YYYY-MM-DD or blank for none" />
              </div>
              <div className="flex justify-end gap-2">
                <Button variant="outline">Cancel</Button>
                <Button variant="primary">Create</Button>
              </div>
            </div>
          </DialogContent>
        </Dialog>
      </div>
      <div className="mt-2 border-t border-rule">
        {relevant.slice(0, 3).map((capability) => (
          <div key={capability.id} className="flex items-center justify-between gap-2 border-b border-rule/60 py-2 text-[10px]">
            <span className="min-w-0"><span className="block truncate font-mono">{capability.id}</span><span className="block truncate text-muted">{capability.scope} · {capability.recipient}</span></span>
            <Button size="sm" variant="outline" disabled={capability.status === "revoked"} onClick={() => revoke.mutate(capability.id)}>{capability.status === "revoked" ? "Revoked" : "Revoke"}</Button>
          </div>
        ))}
        {relevant.length === 0 && <div className="flex items-center gap-2 py-3 text-xs text-muted"><Share2 className="h-3.5 w-3.5" /> 0</div>}
      </div>
    </div>
  );
}
