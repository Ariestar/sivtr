import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Input as BaseInput, Tooltip } from "nsh/base";
import { cn } from "../lib/utils";
import { Icon } from "../ui/icon";

/** Tooltip bubble matching the native shell; use as a view's `tooltip` prop. */
export function tooltipBubble(
  text: string,
  placement: "top" | "bottom" | "right" = "top",
): JSX.Element {
  return (
    <Tooltip
      placement={placement}
      class="rounded-md border border-rule bg-popover px-2 py-1 shadow-overlay"
    >
      <Text class="text-[11px] text-ink">{text}</Text>
    </Tooltip>
  );
}

/** Masked single-line input wrapping the native Input (shared TextInput has no masked prop). */
export function MaskedInput(props: {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  class?: string;
  testID?: string;
  accessibilityLabel?: string;
}) {
  return (
    <BaseInput
      value={props.value}
      onChange={(event) => props.onChange(event.value)}
      masked
      placeholder={props.placeholder}
      disabled={props.disabled}
      autoCapitalize="none"
      autoCorrect={false}
      autoComplete="new-password"
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel}
      class={cn(
        "h-8 w-full min-w-0 rounded-md border border-rule bg-card px-2.5 text-[13px] text-ink placeholder:text-muted caret-accent focus:border-accent disabled:opacity-50",
        props.class,
      )}
    />
  );
}

/** Pressable checkbox row with accessible checked state. */
export function CheckRow(props: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  text?: string;
  disabled?: boolean;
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
        "flex-row items-center gap-2 active:opacity-80",
        props.disabled && "opacity-50",
      )}
    >
      <View
        class={cn(
          "h-4 w-4 shrink-0 flex-row items-center justify-center rounded-sm border transition-colors",
          props.checked ? "border-accent bg-accent" : "border-rule bg-card",
        )}
      >
        <If when={props.checked}>
          <Icon name="Check" size={11} tone="accent-ink" />
        </If>
      </View>
      <Text class="text-[13px] text-ink">{props.text ?? props.label}</Text>
    </View>
  );
}

/** Label + help + control row used by the Settings form. */
export function FieldRow(props: {
  label: string;
  help?: string;
  children?: JSX.Element;
}) {
  return (
    <View class="grid grid-cols-1 gap-1.5 border-b border-rule/70 py-3 last:border-b-0 sm:grid-cols-[180px_minmax(0,1fr)] sm:items-start sm:gap-4">
      <View class="min-w-0">
        <Text class="text-[13px] font-medium leading-5 text-ink">{props.label}</Text>
        <If when={props.help}>
          {(help) => (
            <Text class="mt-0.5 text-[12px] leading-5 text-muted">{help()}</Text>
          )}
        </If>
      </View>
      <View class="min-w-0 w-full max-w-lg">{props.children}</View>
    </View>
  );
}

/** Read-only label/value detail row used by Cloud, Settings and Session details. */
export function DetailRow(props: {
  label: string;
  value: string;
  class?: string;
}) {
  return (
    <View
      class={cn(
        "grid grid-cols-[112px_minmax(0,1fr)] items-start gap-3 border-b border-rule/70 py-2.5 last:border-b-0 sm:grid-cols-[180px_minmax(0,1fr)]",
        props.class,
      )}
    >
      <Text class="text-[12px] leading-5 text-muted">{props.label}</Text>
      <Text class="min-w-0 font-mono text-[11px] leading-5 text-ink">{props.value}</Text>
    </View>
  );
}

/** Small normal-case section heading used for flat settings/cloud sections. */
export function SectionTitle(props: { children?: JSX.Element }) {
  return <Text class="text-[13px] font-semibold text-ink">{props.children}</Text>;
}
