import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Tooltip } from "nsh/base";
import { signal } from "nsh";
import { cn } from "../lib/utils";
import { Icon } from "../ui/icon";

/** Console-styled tooltip bubble handed to `tooltip` props. */
export function tooltipBubble(
  text: string,
  placement: "top" | "bottom" | "left" | "right" = "bottom",
) {
  return (
    <Tooltip placement={placement} class="rounded-sm border border-rule bg-card px-2 py-1 shadow-overlay">
      <Text class="text-[11px] text-ink">{text}</Text>
    </Tooltip>
  );
}

/** Wraps children with a hover/focus tooltip when text is present. */
export function Tip(props: {
  text?: string | null;
  placement?: "top" | "bottom" | "left" | "right";
  class?: string;
  children?: JSX.Element;
}) {
  return (
    <View
      class={props.class ?? "shrink-0 flex-row items-center"}
      tooltip={props.text ? tooltipBubble(props.text, props.placement ?? "top") : undefined}
    >
      {props.children}
    </View>
  );
}

/** Hairline vertical separator used inside dense toolbars. */
export function ToolbarDivider() {
  return <View class="mx-0.5 h-4 w-px shrink-0 bg-rule" accessibilityElementsHidden={true} />;
}

/** Normal-case section label used instead of mono uppercase micro-labels. */
export function SectionLabel(props: { children?: JSX.Element; class?: string }) {
  return (
    <Text class={cn("text-[12px] font-medium text-muted", props.class)}>{props.children}</Text>
  );
}

/** Accessible console checkbox without native look dependencies. */
export function CheckBox(props: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label?: string;
  disabled?: boolean;
  class?: string;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      role="checkbox"
      accessibilityLabel={props.label}
      accessibilityState={{ checked: props.checked, disabled: props.disabled }}
      disabled={props.disabled}
      onPress={() => {
        if (!props.disabled) props.onChange(!props.checked);
      }}
      class={cn(
        "h-4 w-4 shrink-0 flex-row items-center justify-center rounded-sm border transition-colors active:opacity-80",
        props.checked ? "border-ink bg-ink" : "border-rule bg-card",
        props.disabled && "opacity-50",
        props.class,
      )}
    >
      <If when={props.checked}>
        <Icon name="Check" size={10} color="#FAFAFA" />
      </If>
    </View>
  );
}

/** Lightweight inline disclosure (`<details>` equivalent) with a signal. */
export function Disclosure(props: {
  label: string;
  children?: JSX.Element;
  header?: JSX.Element;
  class?: string;
  contentClass?: string;
  defaultOpen?: boolean;
  testID?: string;
}) {
  const open = signal(props.defaultOpen ?? false);
  return (
    <View class={props.class} testID={props.testID}>
      <View
        class="flex-row items-start gap-1.5 active:opacity-80"
        role="button"
        accessibilityLabel={props.label}
        accessibilityState={{ expanded: open() }}
        onPress={() => open.update((value) => !value)}
      >
        <Icon
          name={open() ? "ChevronDown" : "ChevronRight"}
          size={12}
          tone="muted"
          class="mt-0.5"
        />
        <View class="min-w-0 flex-1">{props.header ?? (
          <Text class="text-xs font-medium text-muted">{props.label}</Text>
        )}</View>
      </View>
      <If when={open()}>
        <View class={props.contentClass ?? "mt-2"}>{props.children}</View>
      </If>
    </View>
  );
}

/** Inline danger notice used across Studio panels. */
export function ErrorNote(props: { message: string; class?: string; role?: "alert" | "status" }) {
  return (
    <View
      class={cn("border-l-2 border-danger bg-danger/5 px-2.5 py-1.5", props.class)}
      role={props.role ?? "alert"}
    >
      <Text class="text-[11px] leading-5 text-danger">{props.message}</Text>
    </View>
  );
}

/** Inline warning notice (stale previews, guards). */
export function WarnNote(props: { children?: JSX.Element; class?: string }) {
  return (
    <View class={cn("border-l-2 border-warn bg-warn/5 px-2.5 py-1.5", props.class)} role="alert">
      <Text class="text-[11px] leading-5 text-warn">{props.children}</Text>
    </View>
  );
}

/** Inline success/notice banner. */
export function NoticeNote(props: { message: string; class?: string }) {
  return (
    <View
      class={cn("border-l-2 border-verified bg-verified/5 px-2.5 py-1.5", props.class)}
      role="status"
    >
      <Text class="text-[11px] leading-5 text-ink">{props.message}</Text>
    </View>
  );
}
