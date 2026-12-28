import type { JSX } from "nsh";
import { effect, keymap, resource, Text, View, windowSize } from "nsh";
import { Menu } from "nsh/desktop";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { APP_SHORTCUTS, applicationMenuItems } from "./commands";
import { CommandPalette } from "./command-palette";
import { ThreadSelectionBar } from "./selection-bar";
import { activeNav, currentThreadId, navigate, navTarget, route, routeTitle } from "./router";
import { sidebarOpen, sidebarWidth, openPalette } from "./shell-state";
import { RouteToolbar } from "./toolbar";
import {
  refreshCloudStatus,
  refreshWorkspaceFacets,
  syncSummary,
  threadRefreshVersion,
} from "./thread-state";
import { desk, focusMode, interrupt, refreshDesk } from "./attention-state";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "../ui/icon";
import { ScrollArea } from "../ui/scroll";
import { ToastHost } from "../ui/toast";
import { WorkSidebar } from "../screens/work-sidebar";
import { WorkHome } from "../screens/work-home";
import { AttentionScreen } from "../screens/attention";
import { TerminalHistoryScreen } from "../screens/terminal-history";
import { ThreadsScreen } from "../screens/threads";
import { SettingsScreen } from "../screens/settings";

const MOBILE_ITEMS: { key: "home" | "inbox" | "threads" | "terminal" | "tasks" | "replica" | "settings"; label: string; icon: IconName }[] = [
  { key: "home", label: "Work", icon: "Focus" },
  { key: "inbox", label: "Inbox", icon: "Activity" },
  { key: "threads", label: "History", icon: "History" },
  { key: "terminal", label: "Terminal", icon: "Terminal" },
  { key: "tasks", label: "Tasks", icon: "CheckCircle2" },
  { key: "replica", label: "Replica", icon: "Cloud" },
  { key: "settings", label: "Settings", icon: "Settings" },
];

function MobileNav() {
  return (
    <ScrollArea
      horizontal
      testID="mobile-nav"
      class="h-12 shrink-0 border-t border-rule bg-sidebar"
      contentClass="flex-row items-center gap-1 px-2"
    >
      <View
        class="h-12 flex-row items-center gap-1"
        accessibilityLabel="Primary navigation"
        role="navigation"
      >
        <Each of={MOBILE_ITEMS} key={(item) => item.key}>
          {(item) => (
            <View
              testID={`mobile-nav-${item().key}`}
              role="button"
              accessibilityLabel={item().label}
              accessibilityState={{ selected: activeNav(route()) === item().key }}
              onPress={() => item().key === "inbox" ? interrupt({ name: "inbox" }) : navigate(navTarget(item().key))}
              class={cn(
                "h-10 min-w-[66px] flex-1 flex-row items-center justify-center gap-1.5 rounded-md active:opacity-70",
                activeNav(route()) === item().key ? "bg-selection text-ink" : "text-muted",
              )}
            >
              <Icon name={item().icon} size={15} tone={activeNav(route()) === item().key ? "ink" : "muted"} />
              <Text class={cn("text-[11px] font-medium", activeNav(route()) === item().key ? "text-ink" : "text-muted")}>
                {item().label}
              </Text>
            </View>
          )}
        </Each>
        <View
          testID="mobile-nav-palette"
          role="button"
          accessibilityLabel="Open command palette"
          onPress={() => openPalette()}
          class="h-10 min-w-[66px] flex-1 flex-row items-center justify-center gap-1.5 rounded-md text-muted active:opacity-70"
        >
          <Icon name="Search" size={15} tone="muted" />
          <Text class="text-[11px] font-medium text-muted">Search</Text>
        </View>
      </View>
    </ScrollArea>
  );
}

function ScreenRouter() {
  const screen = () => {
    const current = route();
    if (current.name === "home") return <WorkHome />;
    if (current.name === "settings") {
      return (
        <View class="flex-1 min-h-0 min-w-0 flex-col bg-background" testID="settings-route">
          <RouteToolbar title={routeTitle(current)} subtitle={syncSummary()} />
          <View class="flex-1 min-h-0 min-w-0">
            <SettingsScreen />
          </View>
        </View>
      );
    }
    if (current.name === "terminal") return <TerminalHistoryScreen />;
    if (current.name === "inbox" || current.name === "tasks") return <AttentionScreen />;
    return <ThreadsScreen />;
  };
  return <View class="flex-1 min-h-0 min-w-0 flex-col bg-background">{screen()}</View>;
}

/** Native attention shell: persistent work navigator, foreground Surface, quiet polling. */
export function AppShell() {
  effect(() => {
    const thread = currentThreadId();
    let closed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function tick() {
      await refreshDesk();
      if (!closed) {
        const busy = desk().activities.some(activity => activity.thread === thread && activity.state === "running");
        timer = setTimeout(() => { void tick(); }, busy ? 750 : 2300);
      }
    }
    void tick();
    return () => {
      closed = true;
      if (timer !== undefined) clearTimeout(timer);
    };
  });

  resource(async () => {
    await Promise.all([refreshCloudStatus(), refreshWorkspaceFacets()]);
    return true;
  });
  resource(
    () => threadRefreshVersion(),
    async () => {
      await refreshWorkspaceFacets();
      return true;
    },
  );

  effect(() => {
    Menu.setApplicationMenu(applicationMenuItems());
  });
  effect(() => {
    const dispose = keymap.bind(APP_SHORTCUTS);
    return dispose;
  });

  const wide = () => windowSize().width >= 900;
  return (
    <View class="flex-1 min-h-0 min-w-0 bg-background" testID="app-shell">
      <View class={cn("flex-1 min-h-0 min-w-0", wide() ? "flex-row" : "flex-col")}>
        <If when={wide()}>
          <ResizablePanelGroup
            axis="horizontal"
            class="flex-1 min-h-0 min-w-0"
            handleClass="bg-rule"
            handleThumbClass="h-5 w-[3px] rounded-full bg-muted opacity-0 group-hover:opacity-40 transition"
            handleAccessibilityLabel="Resize navigator"
          >
            <ResizablePanel
              size={sidebarWidth()}
              minSize={200}
              maxSize={360}
              fixed
              visible={sidebarOpen() && !focusMode()}
              onResize={({ size }) => sidebarWidth.set(size)}
            >
              <WorkSidebar />
            </ResizablePanel>
            <ResizablePanel minSize={520}>
              <ScreenRouter />
            </ResizablePanel>
          </ResizablePanelGroup>
        </If>
        <If when={!wide()}>
          <ScreenRouter />
          <If when={!focusMode()}><MobileNav /></If>
        </If>
      </View>
      <ThreadSelectionBar />
      <ToastHost />
      <CommandPalette />
    </View>
  );
}
