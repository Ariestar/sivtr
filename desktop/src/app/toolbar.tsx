import { Text, View, windowSize } from "nsh";
import { sidebarOpen, toggleSidebar } from "./shell-state";
import { SyncStatus } from "./sync-status";
import { IconButton } from "../ui/button";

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

/** Toolbar for routes that do not provide their own workspace toolbar. */
export function RouteToolbar(props: { title: string }) {
  const wide = () => windowSize().width >= 900;
  return (
    <View class="h-12 shrink-0 flex-row items-center gap-2 border-b border-rule bg-background px-3">
      <If when={wide()}>
        <SidebarToggle />
      </If>
      <Text class="min-w-0 truncate text-[13px] font-semibold text-ink">{props.title}</Text>
      <View class="flex-1" />
      <SyncStatus />
    </View>
  );
}
