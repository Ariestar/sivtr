"use client";

import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Select } from "@/components/ui/select";
import { fetchJson } from "@/lib/utils";
import type { Capability, Session } from "@/lib/types";

function sessionScope(id: string) {
  const separator = id.indexOf("/");
  return `session:${separator >= 0 ? id.slice(separator + 1) : id}`;
}

export function ShareActions({ session }: { session: Session }) {
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<"hosted" | "device">("hosted");
  const [recipient, setRecipient] = useState("");
  const [expiresIn, setExpiresIn] = useState("7d");
  const [includeAttachments, setIncludeAttachments] = useState(true);
  const { data, isError } = useQuery<{ capabilities: Capability[] }>({
    queryKey: ["shares"],
    queryFn: () => fetchJson<{ capabilities: Capability[] }>("/api/shares"),
  });
  const revoke = useMutation({
    mutationFn: async (id: string) => {
      await fetchJson<{ revoked: string }>("/api/shares", {
        method: "DELETE",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ id }),
      });
    },
    onSuccess: () => {
      toast.success("Revoked");
      queryClient.invalidateQueries({ queryKey: ["shares"] });
    },
    onError: () => toast.error("Revoke failed"),
  });
  const create = useMutation({
    mutationFn: () =>
      fetchJson<{ capability_id?: string; url?: string | null }>("/api/shares", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          scope: sessionScope(session.id),
          mode,
          ...(mode === "device" ? { recipient: recipient.trim() } : {}),
          expiresIn,
          includeAttachments,
        }),
      }),
    onSuccess: (data) => {
      if (data.url) {
        void navigator.clipboard?.writeText(data.url);
        toast.success("Read-only link copied", { description: data.url });
      } else {
        toast.success("Share created");
      }
      setOpen(false);
      setRecipient("");
      queryClient.invalidateQueries({ queryKey: ["shares"] });
    },
    onError: (error) => toast.error(error instanceof Error ? error.message : "Create failed"),
  });

  const scope = sessionScope(session.id);
  const relevant = (data?.capabilities ?? []).filter((capability) =>
    capability.scope === scope ||
    capability.scope === `provider:${session.provider}` ||
    capability.scope === "all",
  );

  return (
    <div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[11px] text-muted">
          {isError
            ? "Could not load shares."
            : relevant.length === 0
              ? "No shares for this session."
              : `${relevant.length} ${relevant.length === 1 ? "share" : "shares"}`}
        </span>
        <Dialog open={open} onOpenChange={(next) => {
          if (!next && create.isPending) return;
          setOpen(next);
          if (!next) { setRecipient(""); create.reset(); }
        }}>
          <DialogTrigger asChild>
            <Button size="sm" variant="outline"><Plus className="h-3.5 w-3.5" aria-hidden="true" /> Create share</Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Create share</DialogTitle>
              <DialogDescription>Scope: {session.callNumber}. Links are read-only.</DialogDescription>
            </DialogHeader>
            <form className="space-y-3" onSubmit={(event) => { event.preventDefault(); if (mode === "hosted" || recipient.trim()) create.mutate(); }}>
              <div className="space-y-1.5">
                <label className="text-xs font-medium text-ink" htmlFor="mode">Access</label>
                <Select id="mode" name="mode" value={mode} onChange={(event) => setMode(event.target.value as "hosted" | "device")} className="w-full">
                  <option value="hosted">Web link (anyone with the URL)</option>
                  <option value="device">Device share (registered device)</option>
                </Select>
              </div>
              {mode === "device" ? (
                <div className="space-y-1.5">
                  <label className="text-xs font-medium text-ink" htmlFor="recipient">Recipient</label>
                  <Input id="recipient" name="recipient" value={recipient} onChange={(event) => setRecipient(event.target.value)} placeholder="device name registered on the remote" required />
                </div>
              ) : null}
              <div className="space-y-1.5">
                <label className="text-xs font-medium text-ink" htmlFor="expiresIn">Link lifetime</label>
                <Select id="expiresIn" name="expiresIn" value={expiresIn} onChange={(event) => setExpiresIn(event.target.value)} className="w-full">
                  <option value="2h">2 hours</option>
                  <option value="1d">1 day</option>
                  <option value="3d">3 days</option>
                  <option value="7d">7 days</option>
                  <option value="30d">30 days</option>
                </Select>
              </div>
              <label className="flex items-center gap-2 text-xs text-muted">
                <input type="checkbox" checked={includeAttachments} onChange={(event) => setIncludeAttachments(event.target.checked)} />
                Include images and attachments
              </label>
              <p className="text-[11px] leading-4 text-muted">{mode === "hosted" ? "The link is served by sivtr and revocable from this page." : "The recipient device must already be registered on the cloud remote."}</p>
              {create.isError ? <p className="text-[11px] text-danger">{create.error instanceof Error ? create.error.message : "Create failed"}</p> : null}
              <div className="flex justify-end gap-2">
                <DialogClose asChild><Button type="button" variant="outline" disabled={create.isPending}>Cancel</Button></DialogClose>
                <Button type="submit" variant="primary" disabled={(mode === "device" && !recipient.trim()) || create.isPending}>{create.isPending ? "Creating…" : "Create"}</Button>
              </div>
            </form>
          </DialogContent>
        </Dialog>
      </div>
      {relevant.length > 0 ? (
        <div className="mt-2 divide-y divide-rule border-t border-rule">
          {relevant.slice(0, 3).map((capability) => (
            <div key={capability.id} className="flex items-center justify-between gap-2 py-2.5">
              <span className="min-w-0">
                <span className="block truncate font-mono text-[11px] text-ink" title={capability.id}>{capability.id}</span>
                <span className="mt-0.5 block truncate text-[11px] text-muted" title={capability.transport === "hosted" ? capability.target ?? undefined : `${capability.scope ?? "—"}, ${capability.direction}`}>
                  {capability.transport === "hosted" ? capability.target : `${capability.scope ?? "—"}, ${capability.direction}`}
                </span>
              </span>
              <Button size="sm" variant="outline" disabled={capability.transport === "peer" || revoke.isPending} onClick={() => revoke.mutate(capability.id)}>
                {capability.transport === "peer" ? "Peer" : capability.direction === "incoming" ? "Detach" : capability.status === "expired" ? "Clear" : "Revoke"}
              </Button>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}
