import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { cn } from "../lib/utils";

export type BadgeVariant = "default" | "verified" | "warning" | "danger";

function variantClass(variant: BadgeVariant | undefined): string {
  switch (variant) {
    case "verified":
      return "border-verified/30 bg-verified/10 text-verified";
    case "warning":
      return "border-warn/30 bg-warn/10 text-warn";
    case "danger":
      return "border-danger/30 bg-danger/10 text-danger";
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
        "shrink-0 flex-row items-center gap-1 rounded-full border px-2 py-0.5",
        variantClass(props.variant),
        props.class,
      )}
    >
      {props.label !== undefined ? (
        <Text class="text-[11px] font-medium leading-4">
          {props.label}
        </Text>
      ) : (
        props.children
      )}
    </View>
  );
}
