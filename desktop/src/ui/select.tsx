import { Text, View } from "nsh";
import { Select as BaseSelect } from "nsh/base";
import { cn } from "../lib/utils";
import { Icon } from "./icon";

export type SelectOption = {
  value: string;
  title: string;
  disabled?: boolean;
};

export type SelectProps = {
  value: string | null;
  options: SelectOption[];
  onChange: (value: string | null) => void;
  placeholder?: string;
  accessibilityLabel?: string;
  disabled?: boolean;
  searchable?: boolean;
  class?: string;
  popupClass?: string;
  itemClass?: string;
  testID?: string;
};

/** Single-value select with a native-styled trigger and native popup. */
export function Select(props: SelectProps) {
  const selectedTitle = () => {
    const match = props.options.find((option) => option.value === props.value);
    return match ? match.title : (props.placeholder ?? "Select");
  };
  return (
    <BaseSelect
      items={props.options}
      value={props.value}
      onChange={(event) => props.onChange(event.value)}
      disabled={props.disabled}
      searchable={props.searchable}
      accessibilityLabel={props.accessibilityLabel}
      testID={props.testID}
      offset={4}
      popupClass={cn(
        "rounded-md border border-rule bg-popover p-1 shadow-overlay",
        props.popupClass,
      )}
      backdropClass="bg-ink/20"
      itemClass={cn(
        "rounded-sm px-2 py-1.5 text-[13px] text-ink focus:bg-selection selected:font-medium disabled:opacity-50",
        props.itemClass,
      )}
      listClass="max-h-[280px]"
      trigger={
        <View
          class={cn(
            "h-8 min-w-0 flex-row items-center justify-between gap-2 rounded-md border border-rule bg-card px-2.5 text-[13px] text-ink hover:bg-surface active:opacity-90 disabled:opacity-50",
            props.class,
          )}
        >
          <Text class="min-w-0 flex-1 truncate text-[13px] text-ink">{selectedTitle()}</Text>
          <Icon name="ChevronDown" size={12} tone="muted" />
        </View>
      }
    />
  );
}
