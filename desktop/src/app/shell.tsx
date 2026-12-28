import type { JSX } from "nsh";
import { computed, effect, keymap, resource, Scroll, signal, Text, View, windowSize } from "nsh";
import { Menu } from "nsh/desktop";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { APP_SHORTCUTS, applicationMenuItems, shortcutLabel } from "./commands";
import { TerminalHistoryScreen } from '../screens/terminal-history';
import { AttentionScreen, ReturnButton } from '../screens/attention';
import { desk, deskError, focusMode, inspectId, interrupt, refreshDesk, returnStack } from './attention-state';
import { currentThreadId } from './router';
import { CommandPalette } from "./command-palette";
import { ThreadSelectionBar } from "./selection-bar";
import { activeNav, navigate, navTarget, route, routeTitle, type NavKey } from "./router";
import { paletteOpen, sidebarOpen, sidebarWidth } from "./shell-state";
import { RouteToolbar } from "./toolbar";
import {
  refreshCloudStatus,
  refreshWorkspaceFacets,
  syncSummary,
  threadPoolTotal,
  threadRefreshVersion,
  workspaceSelection,
} from "./thread-state";
import { tooltipBubble } from "../console/controls";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "../ui/icon";
import { ToastHost } from "../ui/toast";
import { ThreadsScreen } from "../screens/threads";
import { SettingsScreen } from "../screens/settings";

const FOOTER_ITEMS: { key: NavKey; label: string; icon: IconName }[] = [
  { key: "replica", label: "Replica", icon: "Cloud" },
  { key: "settings", label: "Settings", icon: "Settings" },
];

const MOBILE_ITEMS: { key: NavKey; label: string; icon: IconName }[] = [
  { key: "home", label: "Now", icon: "Focus" },
  { key: "inbox", label: "Inbox", icon: "Activity" },
  { key: "tasks", label: "Tasks", icon: "CheckCircle2" },
  { key: "terminal", label: "Terminal", icon: "Terminal" },
  { key: "threads", label: "Threads", icon: "Layers" },
  { key: "replica", label: "Replica", icon: "Cloud" },
  { key: "settings", label: "Settings", icon: "Settings" },
];

const nonQuietRequestCount = computed(
  () => desk().requests.filter((request) => desk().policies[request.thread] !== "quiet").length,
);

function attentionAnnouncement(count: number): string {
  if (count <= 0) return "No requests need attention";
  return count === 1 ? "1 request needs attention" : `${count} requests need attention`;
}

function SidebarItem(props: {
  label: string;
  icon: IconName;
  selected: boolean;
  onPress: () => void;
  count?: number;
  meta?: string;
  tooltip?: string;
  testID?: string;
}) {
  return (
    <View
      testID={props.testID}
      role="button"
      accessibilityLabel={props.label}
      accessibilityState={{ selected: props.selected }}
      tooltip={props.tooltip ? tooltipBubble(props.tooltip, "right") : undefined}
      onPress={props.onPress}
      class={cn(
        "h-[30px] flex-row items-center gap-2 rounded-md px-2 active:opacity-80",
        props.selected
          ? "bg-selection text-ink"
          : "text-sidebar-foreground/80 hover:bg-sidebar-accent hover:text-ink",
      )}
    >
      <Icon name={props.icon} size={15} tone={props.selected ? "ink" : "muted"} />
      <Text
        class={cn(
          "min-w-0 flex-1 shrink truncate text-[13px]",
          props.selected ? "font-medium text-ink" : "text-ink/85",
        )}
      >
        {props.label}
      </Text>
      {props.count !== undefined ? (
        <Text class="shrink-0 text-[11px] tabular-nums text-muted">{String(props.count)}</Text>
      ) : null}
      {props.meta ? (
        <Text class="shrink-0 text-[11px] text-muted">{props.meta}</Text>
      ) : null}
    </View>
  );
}

function Sidebar() {
  return (
    <View
      class="flex-1 min-h-0 min-w-0 flex-col bg-sidebar border-r border-sidebar-border"
      accessibilityLabel="Primary navigation"
      role="navigation"
      testID="app-sidebar"
    >
      {/* No duplicate app brand/icon: the native window title bar owns the app mark. */}
      <View class="h-11 shrink-0 items-center justify-center px-2">
        <View
          role="button"
          accessibilityLabel="Open command palette"
          testID="command-palette-trigger"
          onPress={() => paletteOpen.set(true)}
          class="h-8 w-full flex-row items-center gap-2 rounded-md border border-sidebar-border bg-background px-2 hover:bg-sidebar-accent active:opacity-80"
        >
          <Icon name="Search" size={13} tone="muted" />
          <Text class="min-w-0 flex-1 shrink truncate text-[12px] text-muted">Search commands</Text>
          <Text class="shrink-0 font-mono text-[11px] text-muted">{shortcutLabel("mod+k")}</Text>
        </View>
      </View>

      <Scroll class="min-h-0 flex-1" contentClass="px-2 pb-3 gap-0.5">
        <View class="flex-row items-center justify-between px-2 pb-1 pt-2">
          <Text class="text-[11px] font-medium text-muted">Focus</Text>
        </View>
        <SidebarItem
          testID="nav-home"
          label="Now"
          icon="Focus"
          selected={activeNav(route()) === "home"}
          onPress={() => navigate(navTarget("home"))}
        />
        <SidebarItem label="Inbox" testID="nav-inbox" icon="Activity" count={desk().requests.filter(r => desk().policies[r.thread] !== 'quiet').length || undefined} selected={route().name === 'inbox'} onPress={() => interrupt({name: 'inbox'})} />
        <SidebarItem label="Tasks" testID="nav-tasks" icon="CheckCircle2" selected={route().name === 'tasks'} onPress={() => navigate({name: 'tasks'})} />
        <If when={!!deskError()}><Text class="px-2 py-1 text-[11px] text-danger">{deskError()}</Text></If>
        <If when={returnStack().length > 0 && route().name !== 'inbox'}><ReturnButton /></If>
        <If when={desk().activities.some(a => !a.parent && (a.state === 'running' || a.state === 'waiting'))}>
          <Text class="px-2 pb-1 pt-4 text-[11px] font-medium text-muted">Background</Text>
          <Each of={desk().activities.filter(a => !a.parent && (a.state === 'running' || a.state === 'waiting'))} key={a => a.id}>
            {a => <SidebarItem testID={`live-${a().id}`} label={a().title} icon={a().kind === 'terminal' ? 'Terminal' : 'Bot'} selected={inspectId() === a().id} meta={a().state} onPress={() => interrupt({name:'threads',threadId:a().thread},a().id)} />}
          </Each>
        </If>
        <Text class="px-2 pb-1 pt-4 text-[11px] font-medium text-muted">Browse</Text>
        <SidebarItem
          testID="nav-threads"
          label="All Threads"
          icon="ListTree"
          count={threadPoolTotal()}
          selected={activeNav(route()) === "threads"}
          onPress={() => {
            workspaceSelection.set(null);
            navigate(navTarget("threads"));
          }}
        />
        <SidebarItem label="Terminal history" testID="nav-terminal" icon="Terminal" selected={route().name === 'terminal'} onPress={() => navigate({name:'terminal'})} />
        <SidebarItem
          testID="nav-archive"
          label="Archive"
          icon="History"
          selected={activeNav(route()) === "archive"}
          onPress={() => navigate(navTarget("archive"))}
        />
      </Scroll>

      <View class="shrink-0 gap-0.5 border-t border-sidebar-border p-2">
        <Each of={FOOTER_ITEMS} key={(item) => item.key}>
          {(item) => (
            <SidebarItem
              testID={`nav-${item().key}`}
              label={item().label}
              icon={item().icon}
              selected={activeNav(route()) === item().key}
              onPress={() => item().key === 'inbox' ? interrupt({ name: 'inbox' }) : navigate(navTarget(item().key))}
            />
          )}
        </Each>
      </View>
    </View>
  );
}

function MobileNav() {
  return (
    <View
      class="h-12 shrink-0 flex-row items-center gap-1 border-t border-rule bg-sidebar px-2"
      accessibilityLabel="Primary navigation"
      role="navigation"
      testID="mobile-nav"
    >
      <Each of={MOBILE_ITEMS} key={(item) => item.key}>
        {(item) => (
          <View
            testID={`mobile-nav-${item().key}`}
            role="button"
            accessibilityLabel={item().label}
            accessibilityState={{ selected: activeNav(route()) === item().key }}
            onPress={() => item().key === 'inbox' ? interrupt({ name: 'inbox' }) : navigate(navTarget(item().key))}
            class={cn(
              "h-10 flex-1 flex-row items-center justify-center gap-1.5 rounded-md active:opacity-70",
              activeNav(route()) === item().key ? "bg-selection text-ink" : "text-muted",
            )}
          >
            <Icon
              name={item().icon}
              size={16}
              tone={activeNav(route()) === item().key ? "ink" : "muted"}
            />
            <Text
              class={cn(
                "text-[11px] font-medium",
                activeNav(route()) === item().key ? "text-ink" : "text-muted",
              )}
            >
              {item().label}
            </Text>
          </View>
        )}
      </Each>
    </View>
  );
}

function ScreenRouter() {
  const screen = () => {
    const current = route();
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
    if (current.name === 'terminal') return <TerminalHistoryScreen />;
    if (current.name === 'inbox' || current.name === 'tasks') return <AttentionScreen />;
    return <ThreadsScreen />;
  };
  return <View class="flex-1 min-h-0 min-w-0 flex-col bg-background">{screen()}</View>;
}

export function AppShell() {
  effect(() => {
    const thread = currentThreadId();
    if (!thread) queueMicrotask(() => { if (!currentThreadId()) focusMode.set(false); });
    let closed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function tick() {
      await refreshDesk();
      if (!closed) {
        const busy = desk().activities.some(a => a.thread === thread && a.state === 'running');
        timer = setTimeout(() => { void tick(); }, busy ? 750 : 2300);
      }
    }
    void tick();
    return () => { closed = true; if (timer !== undefined) clearTimeout(timer); };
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
            handleAccessibilityLabel="Resize sidebar"
          >
            <ResizablePanel
              size={sidebarWidth()}
              minSize={190}
              maxSize={320}
              fixed
              visible={sidebarOpen() && !focusMode()}
              onResize={({ size }) => sidebarWidth.set(size)}
            >
              <Sidebar />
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
      <View
        testID="attention-live-region"
        role="status"
        accessibilityLiveRegion="polite"
        accessibilityLabel={attentionAnnouncement(nonQuietRequestCount())}
        style={{ position: "absolute", width: 1, height: 1, opacity: 0, overflow: "hidden", pointerEvents: "none" }}
      >
        <Text class="text-[11px]">{attentionAnnouncement(nonQuietRequestCount())}</Text>
      </View>
      <ToastHost />
      <CommandPalette />
    </View>
  );
}
