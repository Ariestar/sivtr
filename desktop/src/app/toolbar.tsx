import type { JSX } from "nsh";
import { Text, View, windowSize } from "nsh";
import { sidebarOpen, toggleSidebar } from "./shell-state";
import { syncBusy, syncNow, syncSummary } from "./thread-state";
import { IconButton } from "../ui/button";
import { Icon } from "../ui/icon";

export function SidebarToggle() {
  const label = () => (sidebarOpen() ? "Hide sidebar" : "Show sidebar");
  return (
    <IconButton
      icon={sidebarOpen() ? "PanelLeftClose" : "PanelLeftOpen"}
      label={label()}
      variant="ghost"
      class="h-7 w-7"
      iconSize={15}
      onPress={toggleSidebar}
      testID="sidebar-toggle"
    />
  );
}

/** Toolbar Thread sync chip backed by the Thread graph replica. */
export function ThreadSyncChip() {
  return (
    <View
      testID="thread-sync-chip"
      role="button"
      accessibilityLabel={`Thread sync: ${syncSummary()}`}
      onPress={() => {
        void syncNow("both");
      }}
      class="h-8 shrink-0 flex-row items-center gap-1.5 rounded-md px-2 hover:bg-surface active:opacity-80"
    >
      <Icon
        name={syncBusy() ? "LoaderCircle" : "Cloud"}
        size={14}
        tone="muted"
        class={syncBusy() ? "animate-spin" : undefined}
      />
      <Text class="text-[12px] font-medium text-muted">{syncBusy() ? "Syncing…" : syncSummary()}</Text>
    </View>
  );
}

/** Toolbar for Thread workspace routes. */
export function RouteToolbar(props: { title: string; subtitle?: string; actions?: JSX.Element }) {
  const wide = () => windowSize().width >= 900;
  return (
    <View class="h-12 shrink-0 flex-row items-center gap-2 border-b border-rule bg-background px-3">
      <If when={wide()}>
        <SidebarToggle />
      </If>
      <View class="min-w-0 flex-1 shrink flex-row items-baseline gap-2">
        <Text class="min-w-0 shrink truncate text-[13px] font-semibold text-ink" testID="route-title">
          {props.title}
        </Text>
        <If when={props.subtitle}>
          {(subtitle) => (
            <Text class="min-w-0 shrink truncate text-[11px] text-muted">{subtitle()}</Text>
          )}
        </If>
      </View>
      <View class="shrink-0 flex-row items-center gap-1.5">{props.actions}</View>
      <ThreadSyncChip />
    </View>
  );
}
