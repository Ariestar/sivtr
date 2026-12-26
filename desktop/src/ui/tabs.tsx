import { Text } from "nsh";
import { Tab, Tabs as BaseTabs } from "nsh/base";
import { cn } from "../lib/utils";

export type TabItem = {
  value: string;
  label: string;
  disabled?: boolean;
};

/** Underlined native tab bar. */
export function Tabs(props: {
  items: TabItem[];
  value: string;
  onChange: (value: string) => void;
  class?: string;
  accessibilityLabel?: string;
}) {
  return (
    <BaseTabs
      orientation="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      indicatorClass="bottom-0 h-[2px] bg-ink"
      class={cn("shrink-0 flex-row border-b border-rule", props.class)}
    >
      <Each of={props.items} key={(item) => item.value}>
        {(item) => (
          <Tab
            selected={item().value === props.value}
            disabled={item().disabled}
            onPress={() => props.onChange(item().value)}
            class="px-3 py-2.5 text-[13px] font-medium text-muted hover:text-ink selected:text-ink disabled:opacity-50"
          >
            <Text class="text-[13px] font-medium">{item().label}</Text>
          </Tab>
        )}
      </Each>
    </BaseTabs>
  );
}

/** Compact pill-tab control for workbench subviews and filters. */
export function Segmented(props: {
  items: TabItem[];
  value: string;
  onChange: (value: string) => void;
  class?: string;
  accessibilityLabel?: string;
}) {
  return (
    <BaseTabs
      orientation="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      indicatorClass="inset-y-1 rounded-sm bg-card shadow-sm"
      class={cn("shrink-0 flex-row rounded-md border border-rule bg-surface p-1", props.class)}
    >
      <Each of={props.items} key={(item) => item.value}>
        {(item) => (
          <Tab
            selected={item().value === props.value}
            disabled={item().disabled}
            onPress={() => props.onChange(item().value)}
            class="h-7 items-center justify-center rounded-sm px-2.5 text-[13px] font-medium text-muted selected:text-ink disabled:opacity-50"
          >
            <Text class="text-[13px] font-medium">{item().label}</Text>
          </Tab>
        )}
      </Each>
    </BaseTabs>
  );
}
