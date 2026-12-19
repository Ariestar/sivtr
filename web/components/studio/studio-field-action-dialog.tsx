"use client";

import { useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import type { StudioFieldAction, StudioFieldActionContext } from "@/lib/studio-editor";

const HEX_KEY = /^[0-9a-fA-F]{64}$/;

export type PendingStudioFieldAction = {
  action: StudioFieldAction;
  context: StudioFieldActionContext;
};

export type StudioFieldActionDialogProps = {
  pending: PendingStudioFieldAction | null;
  busy: boolean;
  onCancel: () => void;
  onConfirm: (key?: string) => void;
};

function FieldActionDialogForm({
  pending,
  busy,
  onCancel,
  onConfirm,
}: Omit<StudioFieldActionDialogProps, "pending"> & { pending: PendingStudioFieldAction }) {
  const confirmation = pending.action.confirmation;
  const requiresKey = confirmation?.requiresKey === true;
  // The key lives only in this local input state for the current confirmation.
  const [key, setKey] = useState("");
  const keyReady = !requiresKey || HEX_KEY.test(key);

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        if (busy || !keyReady) return;
        const supplied = requiresKey ? key : undefined;
        setKey("");
        onConfirm(supplied);
      }}
    >
      <DialogHeader>
        <DialogTitle>{confirmation?.title ?? pending.action.label}</DialogTitle>
        <DialogDescription>
          {confirmation?.description ?? pending.action.description}
        </DialogDescription>
      </DialogHeader>
      <p className="mt-3 text-[11px] leading-5 text-muted">
        Target: item #{pending.context.position}, {pending.context.fields.length} field(s) on revision{" "}
        <span className="font-mono">{pending.context.revision.slice(0, 12)}</span>. The current revision and captured
        source stay stored and addressable.
      </p>
      {requiresKey ? (
        <label className="mt-3 block text-[11px] leading-5 text-muted">
          Field key (64 hexadecimal characters = 32 raw bytes)
          <Input
            type="password"
            value={key}
            onChange={(event) => setKey(event.target.value)}
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-label="Field key (64 hexadecimal characters)"
            placeholder="64 hex characters"
            maxLength={64}
            className="mt-1 font-mono"
          />
          <span className="mt-1 block text-[11px] leading-5 text-muted">
            {key.length > 0 && !keyReady
              ? `Enter exactly 64 hexadecimal characters (${key.length}/64).`
              : "Kept only for this request in memory: cleared on submit, never stored, logged, or placed in a URL."}
          </span>
        </label>
      ) : null}
      <div className="mt-4 flex justify-end gap-2">
        <Button type="button" variant="outline" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        <Button type="submit" variant="primary" disabled={busy || !keyReady}>
          {confirmation?.confirmLabel ?? pending.action.label}
        </Button>
      </div>
    </form>
  );
}

export function StudioFieldActionDialog({
  pending,
  busy,
  onCancel,
  onConfirm,
}: StudioFieldActionDialogProps) {
  if (!pending || !pending.action.confirmation) return null;
  return (
    <Dialog open onOpenChange={(open) => { if (!open) onCancel(); }}>
      <DialogContent>
        <FieldActionDialogForm
          key={`${pending.action.id}:${pending.context.revision}:${pending.context.position}`}
          pending={pending}
          busy={busy}
          onCancel={onCancel}
          onConfirm={onConfirm}
        />
      </DialogContent>
    </Dialog>
  );
}
