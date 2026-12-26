import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Button as BaseButton, Tooltip } from "nsh/base";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "./icon";

export type ButtonVariant = "primary" | "default" | "outline" | "ghost" | "danger-outline";
export type ButtonSize = "default" | "sm" | "icon";

function variantClass(variant: ButtonVariant | undefined): string {
  switch (variant ?? "primary") {
    case "outline":
      return "border border-rule bg-card text-ink hover:bg-surface";
    case "ghost":
      return "bg-transparent text-ink hover:bg-surface";
    case "danger-outline":
      return "border border-danger/40 bg-card text-danger hover:bg-danger/10";
    case "default":
    case "primary":
      return "bg-accent text-accent-ink hover:bg-accent/90";
  }
}

export type ButtonProps = {
  variant?: ButtonVariant;
  size?: ButtonSize;
  disabled?: boolean;
  busy?: boolean;
  onPress?: () => void;
  class?: string;
  children?: JSX.Element;
  accessibilityLabel?: string;
  testID?: string;
};

/** Native press target styled with the console's button vocabulary. */
export function Button(props: ButtonProps) {
  return (
    <BaseButton
      disabled={props.disabled}
      busy={props.busy}
      onPress={props.onPress}
      accessibilityLabel={props.accessibilityLabel}
      testID={props.testID}
      class={cn(
        "h-8 shrink-0 flex flex-row items-center justify-center gap-1.5 whitespace-nowrap rounded-md px-3 text-[13px] font-medium transition-colors focus-visible:ring-2 focus-visible:ring-ring active:opacity-90 disabled:opacity-50",
        props.size === "sm" && "h-7 px-2.5",
        props.size === "icon" && "w-8 px-0",
        variantClass(props.variant),
        props.class,
      )}
    >
      {props.children}
    </BaseButton>
  );
}

export function IconButton(props: {
  icon: IconName;
  label: string;
  variant?: ButtonVariant;
  onPress?: () => void;
  disabled?: boolean;
  class?: string;
  testID?: string;
  iconSize?: number;
  iconColor?: string;
}) {
  return (
    <BaseButton
      disabled={props.disabled}
      onPress={props.onPress}
      accessibilityLabel={props.label}
      testID={props.testID}
      tooltip={
        <Tooltip
          placement="bottom"
          class="rounded-md border border-rule bg-popover px-2 py-1 shadow-overlay"
        >
          <Text class="text-[11px] text-ink">{props.label}</Text>
        </Tooltip>
      }
      class={cn(
        "h-8 w-8 shrink-0 flex flex-row items-center justify-center rounded-md transition-colors focus-visible:ring-2 focus-visible:ring-ring active:opacity-90 disabled:opacity-50",
        variantClass(props.variant ?? "ghost"),
        props.class,
      )}
    >
      <Icon
        name={props.icon}
        size={props.iconSize ?? 15}
        color={props.iconColor}
        tone={props.variant === "primary" || props.variant === "default" ? "accent-ink" : "ink"}
      />
    </BaseButton>
  );
}

/** Pressable text link styled like a quiet console action. */
export function TextLink(props: {
  label: string;
  onPress: () => void;
  class?: string;
}) {
  return (
    <BaseButton
      onPress={props.onPress}
      class={cn("shrink-0 flex-row items-center gap-1 rounded-sm px-1 py-0.5 active:opacity-60", props.class)}
    >
      <Text class="text-[13px] text-muted hover:text-ink">{props.label}</Text>
    </BaseButton>
  );
}

/** Bare inline icon button used inside dense rows (no chrome). */
export function GlyphButton(props: {
  icon: IconName;
  label: string;
  onPress?: () => void;
  class?: string;
  color?: string;
  tone?: "muted" | "ink" | "paper" | "danger" | "verified" | "warn" | "accent-ink" | "rail-focus";
  size?: number;
}) {
  return (
    <BaseButton
      onPress={props.onPress}
      accessibilityLabel={props.label}
      class={cn("h-7 w-7 shrink-0 flex-row items-center justify-center rounded-md hover:bg-surface active:opacity-70", props.class)}
    >
      <Icon name={props.icon} size={props.size ?? 14} color={props.color} tone={props.tone ?? "muted"} />
    </BaseButton>
  );
}

export function ButtonLabel(props: { children?: JSX.Element }) {
  return <View class="flex-row items-center gap-1.5">{props.children}</View>;
}
