"use client";

import type { ReactNode } from "react";
import { Info, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { cn } from "@/lib/utils";

export type CloudTone = "verified" | "warn" | "danger" | "muted";

export function cloudToneClass(tone: CloudTone): string {
  switch (tone) {
    case "verified":
      return "border-verified/60 bg-verified/10 text-verified";
    case "warn":
      return "border-warn/60 bg-warn/10 text-warn";
    case "danger":
      return "border-danger/60 bg-danger/10 text-danger";
    default:
      return "border-rule bg-surface text-muted";
  }
}

export function CloudChip({
  tone,
  children,
  title,
}: {
  tone: CloudTone;
  children: ReactNode;
  title?: string;
}) {
  return (
    <span
      title={title}
      className={cn(
        "inline-flex shrink-0 items-center border px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-wide",
        cloudToneClass(tone),
      )}
    >
      {children}
    </span>
  );
}

export function CloudError({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <div role="alert" className="flex items-start gap-2 border border-danger/40 bg-danger/5 px-2 py-1.5 text-[10px] text-danger">
      <Info className="mt-0.5 h-3 w-3 shrink-0" />
      <span className="min-w-0 flex-1 break-words">{message}</span>
    </div>
  );
}

export function CloudNotice({
  message,
  onDismiss,
}: {
  message: string | null;
  onDismiss?: () => void;
}) {
  if (!message) return null;
  return (
    <div className="flex items-start gap-2 border border-rule bg-surface px-2 py-1.5 text-[10px] text-muted">
      <Info className="mt-0.5 h-3 w-3 shrink-0" />
      <span className="min-w-0 flex-1 break-words">{message}</span>
      {onDismiss ? (
        <button type="button" aria-label="Dismiss notice" onClick={onDismiss} className="shrink-0">
          <X className="h-3 w-3" />
        </button>
      ) : null}
    </div>
  );
}

export function CloudDetails({
  rows,
  columns = 2,
}: {
  rows: { label: string; value: ReactNode; mono?: boolean }[];
  columns?: 2 | 3;
}) {
  if (rows.length === 0) return null;
  return (
    <dl className={cn("grid gap-x-3 gap-y-1 text-[10px]", columns === 3 ? "sm:grid-cols-3" : "sm:grid-cols-2")}>
      {rows.map((row) => (
        <div key={row.label} className="min-w-0">
          <dt className="text-muted">{row.label}</dt>
          <dd className={cn("min-w-0 break-words text-ink", row.mono !== false && "font-mono")}>
            {row.value}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export type CloudConfirmSpec = {
  title: string;
  description: string;
  confirmLabel: string;
  details?: { label: string; value: ReactNode }[];
  extra?: ReactNode;
  onConfirm: () => void;
};

export function CloudConfirmDialog({
  spec,
  busy,
  onCancel,
}: {
  spec: CloudConfirmSpec | null;
  busy: boolean;
  onCancel: () => void;
}) {
  return (
    <Dialog open={spec !== null} onOpenChange={(open) => { if (!open) onCancel(); }}>
      <DialogContent>
        {spec ? (
          <>
            <DialogHeader>
              <DialogTitle>{spec.title}</DialogTitle>
              <DialogDescription>{spec.description}</DialogDescription>
            </DialogHeader>
            {spec.details && spec.details.length > 0 ? (
              <div className="mb-3 border border-rule bg-paper px-2.5 py-2">
                <CloudDetails rows={spec.details} columns={2} />
              </div>
            ) : null}
            {spec.extra ? <div className="mb-3">{spec.extra}</div> : null}
            <div className="flex justify-end gap-1">
              <Button variant="outline" onClick={onCancel} disabled={busy}>Cancel</Button>
              <Button variant="primary" onClick={spec.onConfirm} disabled={busy}>
                {spec.confirmLabel}
              </Button>
            </div>
          </>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

export function cloudErrorMessage(cause: unknown, fallback: string): string {
  return cause instanceof Error && cause.message ? cause.message : fallback;
}
