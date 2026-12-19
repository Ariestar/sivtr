import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

export const badgeVariants = cva(
  "inline-flex shrink-0 items-center gap-1 rounded-sm border px-1.5 py-0.5 font-mono text-[10px] leading-4 tracking-[0.06em] uppercase",
  {
    variants: {
      variant: {
        default: "border-rule bg-surface text-muted",
        verified: "border-verified/30 bg-verified/5 text-verified",
        warning: "border-warn/30 bg-warn/5 text-warn",
        danger: "border-danger/30 bg-danger/5 text-danger",
      },
    },
    defaultVariants: { variant: "default" },
  },
);

export function Badge({
  className,
  variant,
  ...props
}: React.HTMLAttributes<HTMLSpanElement> & VariantProps<typeof badgeVariants>) {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />;
}
