import type { JSX } from "nsh";
import { effect, keymap, resource, Scroll, signal, Text, View, windowSize } from "nsh";
import { Menu } from "nsh/desktop";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { APP_SHORTCUTS, applicationMenuItems, shortcutLabel } from "./commands";
import { CommandPalette } from "./command-palette";
import { ThreadSelectionBar } from "./selection-bar";
import { activeNav, navigate, navTarget, route, routeTitle, DEFAULT_ROUTE, type NavKey } from "./router";
import { paletteOpen, sidebarOpen, sidebarWidth } from "./shell-state";
import { RouteToolbar } from "./toolbar";
import {
  cloudLoaded,
  cloudReady,
  refreshCloudStatus,
  refreshSpaces,
  spaces,
  spacesError,
  spacesLoaded,
  syncSummary,
  threadRefreshVersion,
} from "./thread-state";
import { tooltipBubble } from "../console/controls";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "../ui/icon";
import { ToastHost } from "../ui/toast";
import { SpaceScreen } from "../screens/space";
import { SettingsScreen } from "../screens/settings";

const FOOTER_ITEMS: { key: NavKey; label: string; icon: IconName }[] = [
  { key: "settings", label: "Settings", icon: "Settings" },
];

const MOBILE_ITEMS: { key: NavKey; label: string; icon: IconName }[] = [
  { key: "spaces", label: "Spaces", icon: "Layers" },
  { key: "settings", label: "Settings", icon: "Settings" },
];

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
  void threadRefreshVersion();
  const spaceList = () => spaces();
  const selectedSpaceId = () => {
    const current = route();
    return current.name === "space" ? current.spaceId : undefined;
  };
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
          <Text class="text-[11px] font-medium text-muted">Spaces</Text>
          <Text class="text-[11px] tabular-nums text-muted">{spaceList().length}</Text>
        </View>
        <Each of={spaceList()} key={(space) => space.id}>
          {(space) => (
            <SidebarItem
              testID={`space-${space().id}`}
              label={space().name}
              icon={space().kind === "team" ? "Bot" : "FolderGit2"}
              count={space().thread_count}
              meta={
                space().policy === "local-only"
                  ? "local"
                  : !cloudLoaded()
                    ? "…"
                    : cloudReady()
                      ? "cloud"
                      : "local"
              }
              tooltip={`${space().name} · policy ${space().policy}${
                space().policy === "cloud-backed" && cloudLoaded() && !cloudReady()
                  ? " · no cloud remote configured"
                  : ""
              }`}
              selected={
                selectedSpaceId() === space().id &&
                (route().name === "space")
              }
              onPress={() =>
                navigate({ name: "space", spaceId: space().id, view: "threads" })
              }
            />
          )}
        </Each>
        <If when={spacesLoaded() && spaceList().length === 0 && !spacesError()}>
          <Text class="px-2 py-1.5 text-[11px] text-muted">No Spaces yet</Text>
        </If>
        <If when={spacesError()}>
          {(error) => (
            <Text class="px-2 py-1.5 text-[11px] text-danger">{error()}</Text>
          )}
        </If>
      </Scroll>

      <View class="shrink-0 gap-0.5 border-t border-sidebar-border p-2">
        <Each of={FOOTER_ITEMS} key={(item) => item.key}>
          {(item) => (
            <SidebarItem
              testID={`nav-${item().key}`}
              label={item().label}
              icon={item().icon}
              selected={activeNav(route()) === item().key}
              onPress={() => navigate(navTarget(item().key))}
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
            onPress={() => navigate(navTarget(item().key))}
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
    if (current.name === "space") {
      return <SpaceScreen />;
    }
    // Legacy route values are not navigable from the Thread shell; return home.
    return <SpaceScreen />;
  };
  return <View class="flex-1 min-h-0 min-w-0 flex-col bg-background">{screen()}</View>;
}

export function AppShell() {
  resource(async () => {
    await Promise.all([refreshSpaces(), refreshCloudStatus()]);
    return true;
  });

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
              visible={sidebarOpen()}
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
          <MobileNav />
        </If>
      </View>
      <ThreadSelectionBar />
      <ToastHost />
      <CommandPalette />
    </View>
  );
}
