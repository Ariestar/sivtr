import * as React from "react";
import { ChevronDown } from "lucide-react";
import { cn } from "@/lib/utils";

export interface SelectProps extends React.SelectHTMLAttributes<HTMLSelectElement> {
  /** `default` is 32px; `sm` (28px) is only for dense filter strips. */
  selectSize?: "default" | "sm";
}

/** Styled native select. `className` sizes the wrapper (e.g. `w-32`). */
export const Select = React.forwardRef<HTMLSelectElement, SelectProps>(
  ({ className, selectSize = "default", children, ...props }, ref) => (
    <span className={cn("relative inline-flex min-w-0", className)}>
      <select
        ref={ref}
        className={cn(
          "h-8 w-full min-w-0 appearance-none rounded-md border border-rule bg-card pl-2.5 pr-7 text-xs text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-offset-1 focus-visible:ring-offset-paper disabled:cursor-not-allowed disabled:opacity-50",
          selectSize === "sm" && "h-7 pr-6 text-[11px]",
        )}
        {...props}
      >
        {children}
      </select>
      <ChevronDown className="pointer-events-none absolute right-2 top-1/2 h-3 w-3 -translate-y-1/2 text-muted" aria-hidden="true" />
    </span>
  ),
);
Select.displayName = "Select";
