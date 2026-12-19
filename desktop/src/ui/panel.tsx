import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "./icon";

/** Flat, square data surface: 1px rule border, card fill, no shadow. */
export function Panel(props: {
  class?: string;
  children?: JSX.Element;
  testID?: string;
  accessibilityLabel?: string;
}) {
  return (
    <View
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel}
      class={cn("min-w-0 border border-rule bg-card", props.class)}
    >
      {props.children}
    </View>
  );
}

/** Uniform 44px panel header with a 14px icon, semibold title, optional mono meta and actions. */
export function PanelHeader(props: {
  icon?: IconName;
  title?: string;
  meta?: string;
  actions?: JSX.Element;
  children?: JSX.Element;
  class?: string;
}) {
  return (
    <View class={cn("h-11 shrink-0 flex-row items-center justify-between gap-3 border-b border-rule px-4", props.class)}>
      {props.children ?? (
        <View class="min-w-0 flex-1 shrink flex-row items-center gap-2">
          <If when={props.icon}>
            {(icon) => <Icon name={icon()} size={14} tone="muted" />}
          </If>
          <If when={props.title}>
            {(title) => (
              <Text class="min-w-0 shrink truncate text-sm font-semibold text-ink">
                {title()}
              </Text>
            )}
          </If>
          <If when={props.meta}>
            {(meta) => <Text class="shrink-0 font-mono text-[11px] tabular-nums text-muted">{meta()}</Text>}
          </If>
        </View>
      )}
      <View class="shrink-0 flex-row items-center gap-2">
        {props.actions}
      </View>
    </View>
  );
}

export function PanelBody(props: {
  class?: string;
  children?: JSX.Element;
}) {
  return <View class={cn("min-w-0", props.class)}>{props.children}</View>;
}

/** Small uppercase mono label for sub-sections inside a panel. */
export function PanelLabel(props: {
  class?: string;
  children?: JSX.Element;
}) {
  return (
    <Text class={cn("font-mono text-[10px] uppercase tracking-[0.08em] text-muted", props.class)}>
      {props.children}
    </Text>
  );
}
