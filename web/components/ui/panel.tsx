import * as React from "react";
import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";

/** Flat, square data surface: 1px rule border, card fill, no shadow. */
export function Panel({ className, ...props }: React.HTMLAttributes<HTMLElement>) {
  return <section className={cn("min-w-0 border border-rule bg-card", className)} {...props} />;
}

/**
 * Uniform 44px panel header: 14px icon + 14px semibold title on the left,
 * optional mono meta or actions on the right.
 */
export function PanelHeader({
  icon: Icon,
  title,
  meta,
  actions,
  children,
  className,
}: {
  icon?: LucideIcon;
  title?: React.ReactNode;
  meta?: React.ReactNode;
  actions?: React.ReactNode;
  children?: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex h-11 shrink-0 items-center justify-between gap-3 border-b border-rule px-4", className)}>
      {children ?? (
        <div className="flex min-w-0 items-center gap-2">
          {Icon ? <Icon className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" /> : null}
          {title ? <h2 className="truncate text-sm font-semibold text-ink">{title}</h2> : null}
          {meta !== undefined && meta !== null ? (
            <span className="shrink-0 font-mono text-[11px] tabular text-muted">{meta}</span>
          ) : null}
        </div>
      )}
      {actions ? <div className="flex shrink-0 items-center gap-2">{actions}</div> : null}
    </div>
  );
}

export function PanelBody({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return <div className={cn("min-w-0", className)} {...props} />;
}

/** Small uppercase mono label used for sub-sections and grouped rows inside a panel. */
export function PanelLabel({ className, ...props }: React.HTMLAttributes<HTMLSpanElement>) {
  return (
    <span
      className={cn("font-mono text-[10px] uppercase tracking-[0.08em] text-muted", className)}
      {...props}
    />
  );
}
