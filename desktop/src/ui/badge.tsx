import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { cn } from "../lib/utils";

export type BadgeVariant = "default" | "verified" | "warning" | "danger";

function variantClass(variant: BadgeVariant | undefined): string {
  switch (variant) {
    case "verified":
      return "border-verified/30 bg-verified/5 text-verified";
    case "warning":
      return "border-warn/30 bg-warn/5 text-warn";
    case "danger":
      return "border-danger/30 bg-danger/5 text-danger";
    default:
      return "border-rule bg-surface text-muted";
  }
}

export function Badge(props: {
  variant?: BadgeVariant;
  label?: string;
  children?: JSX.Element;
  class?: string;
}) {
  return (
    <View
      class={cn(
        "shrink-0 flex-row items-center gap-1 rounded-sm border px-1.5 py-0.5",
        variantClass(props.variant),
        props.class,
      )}
    >
      {props.label !== undefined ? (
        <Text class="font-mono text-[10px] uppercase leading-4 tracking-[0.06em]">
          {props.label}
        </Text>
      ) : (
        props.children
      )}
    </View>
  );
}
