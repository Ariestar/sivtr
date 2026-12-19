import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "./icon";

export function EmptyState(props: {
  icon?: IconName;
  title: string;
  description?: string;
  action?: JSX.Element;
  class?: string;
}) {
  return (
    <View class={cn("items-center justify-center gap-2 px-6 py-10", props.class)}>
      {props.icon ? (
        <View class="h-9 w-9 items-center justify-center rounded-sm border border-rule bg-surface">
          <Icon name={props.icon} size={16} tone="muted" />
        </View>
      ) : undefined}
      <View class="max-w-sm items-center gap-1">
        <Text class="text-center text-[13px] font-medium text-ink">{props.title}</Text>
        {props.description ? (
          <Text class="text-center text-xs leading-5 text-muted">{props.description}</Text>
        ) : undefined}
      </View>
      {props.action ? <View class="mt-2">{props.action}</View> : undefined}
    </View>
  );
}

export function Spinner(props: { label?: string; size?: number; class?: string }) {
  return (
    <View class={cn("flex-row items-center gap-2", props.class)}>
      <Icon name="LoaderCircle" size={props.size ?? 14} tone="muted" class="animate-spin" />
      {props.label ? <Text class="text-xs text-muted">{props.label}</Text> : undefined}
    </View>
  );
}

export function Skeleton(props: { class?: string; width?: number | `${number}%`; height?: number }) {
  return (
    <View
      class={cn("animate-pulse rounded-md bg-ink/10", props.class)}
      style={{ width: props.width, height: props.height }}
    />
  );
}

export function ErrorState(props: {
  title?: string;
  message: string;
  onRetry?: () => void;
}) {
  return (
    <View class="items-center justify-center gap-2 px-6 py-10">
      <View class="h-9 w-9 items-center justify-center rounded-sm border border-danger/30 bg-danger/5">
        <Icon name="TriangleAlert" size={16} tone="danger" />
      </View>
      <Text class="text-center text-[13px] font-medium text-ink">
        {props.title ?? "Could not load this view"}
      </Text>
      <Text class="max-w-md text-center text-xs leading-5 text-muted">{props.message}</Text>
      {props.onRetry ? (
        <View
          class="mt-2 h-7 flex-row items-center rounded-md border border-rule bg-card px-2.5 hover:bg-surface active:opacity-80"
          accessibilityLabel="Retry"
          onPress={props.onRetry}
        >
          <Text class="text-xs font-medium text-ink">Retry</Text>
        </View>
      ) : undefined}
    </View>
  );
}
