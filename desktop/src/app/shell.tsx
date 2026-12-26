import type { JSX } from "nsh";
import { computed, effect, keymap, resource, Scroll, signal, Text, View, windowSize } from "nsh";
import { Menu } from "nsh/desktop";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { cloudState, loadCloudState } from "./cloud-state";
import { APP_SHORTCUTS, applicationMenuItems, shortcutLabel } from "./commands";
import { CommandPalette } from "./command-palette";
import {
  applyLibraryFilters,
  currentLibraryFilters,
  libraryFacets,
  libraryStateFilter,
  libraryTotal,
  openLibraryState,
} from "./library-state";
import { activeNav, navTarget, navigate, route, routeTitle, type NavKey } from "./router";
import { paletteOpen, sidebarOpen, sidebarWidth } from "./shell-state";
import { RouteToolbar } from "./toolbar";
import { tooltipBubble } from "../console/controls";
import { syncStatusSummary } from "../console/cloud-model";
import { LIBRARY_NAV_STATES, workspaceFacets } from "../console/library-model";
import { cn } from "../lib/utils";
import { Icon, type IconName } from "../ui/icon";
import { ToastHost } from "../ui/toast";
import { LibraryScreen } from "../screens/library";
import { SessionScreen } from "../screens/session";
import { StudioScreen } from "../screens/studio";
import { SharesScreen } from "../screens/shares";
import { CloudScreen } from "../screens/cloud";
import { SettingsScreen } from "../screens/settings";

const STATE_ICONS: Record<string, IconName> = {
  active: "FileStack",
  archived: "Bookmark",
  trashed: "Trash2",
};

const STATE_TEST_IDS: Record<string, string> = {
  active: "nav-library",
  archived: "nav-archived",
  trashed: "nav-trashed",
};

const FOOTER_ITEMS: { key: Exclude<NavKey, "library">; label: string; icon: IconName }[] = [
  { key: "shares", label: "Shares", icon: "Share2" },
  { key: "cloud", label: "Cloud", icon: "Cloud" },
  { key: "settings", label: "Settings", icon: "Settings" },
];

const MOBILE_ITEMS: { key: NavKey; label: string; icon: IconName }[] = [
  { key: "library", label: "Library", icon: "LibraryBig" },
  { key: "shares", label: "Shares", icon: "Share2" },
  { key: "cloud", label: "Cloud", icon: "Cloud" },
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
  const workspacesOpen = signal(true);
  const providersOpen = signal(true);
  const workspaceList = computed(() => workspaceFacets(libraryFacets().workspaces));
  const providerList = computed(() => libraryFacets().providers);
  const selected = computed(() => currentLibraryFilters());
  const libraryActive = () => {
    const name = route().name;
    return name === "library" || name === "session" || name === "studio";
  };
  const cloudLabel = () => syncStatusSummary(cloudState()).label;

  return (
    <View
      class="flex-1 min-h-0 min-w-0 flex-col bg-sidebar border-r border-sidebar-border"
      accessibilityLabel="Primary navigation"
      role="navigation"
      testID="app-sidebar"
    >
      <View class="h-12 shrink-0 flex-row items-center gap-2 px-3">
        <View
          role="link"
          accessibilityLabel="sivtr home"
          onPress={() => navigate({ name: "library" })}
          class="flex-row items-center gap-2 rounded-md active:opacity-70"
        >
          <View class="h-5 w-5 items-center justify-center rounded-sm bg-ink">
            <Text class="font-mono text-[11px] font-semibold text-accent-ink">S</Text>
          </View>
          <Text class="text-[13px] font-semibold text-ink">sivtr</Text>
        </View>
      </View>

      <View class="shrink-0 px-2 pb-1.5">
        <View
          role="button"
          accessibilityLabel="Open command palette"
          testID="command-palette-trigger"
          onPress={() => paletteOpen.set(true)}
          class="h-8 flex-row items-center gap-2 rounded-md border border-sidebar-border bg-background px-2 hover:bg-sidebar-accent active:opacity-80"
        >
          <Icon name="Search" size={13} tone="muted" />
          <Text class="min-w-0 flex-1 shrink truncate text-[12px] text-muted">Search commands</Text>
          <Text class="shrink-0 font-mono text-[11px] text-muted">{shortcutLabel("mod+k")}</Text>
        </View>
      </View>

      <Scroll class="min-h-0 flex-1" contentClass="px-2 pb-3 gap-0.5">
        <Text class="px-2 pb-1 pt-2 text-[11px] font-medium text-muted">Library</Text>
        <Each of={LIBRARY_NAV_STATES} key={(item) => item.value}>
          {(item) => (
            <SidebarItem
              testID={STATE_TEST_IDS[item().value]}
              label={item().label}
              icon={STATE_ICONS[item().value] ?? "FileStack"}
              selected={libraryActive() && libraryStateFilter() === item().value}
              count={
                libraryActive() && libraryStateFilter() === item().value
                  ? libraryTotal()
                  : undefined
              }
              onPress={() => openLibraryState(item().value)}
            />
          )}
        </Each>

        <View class="mt-2 gap-0.5">
          <View
            role="button"
            accessibilityLabel="Workspaces"
            accessibilityState={{ expanded: workspacesOpen() }}
            testID="section-workspaces"
            onPress={() => workspacesOpen.update((open) => !open)}
            class="h-7 flex-row items-center gap-1.5 rounded-md px-2 text-muted hover:bg-sidebar-accent"
          >
            <Icon
              name="ChevronRight"
              size={12}
              tone="muted"
              class={cn("transition-transform", workspacesOpen() ? "rotate-90" : "")}
            />
            <Text class="min-w-0 flex-1 truncate text-[11px] font-medium">Workspaces</Text>
            <Text class="shrink-0 text-[11px] tabular-nums text-muted">
              {workspaceList().length}
            </Text>
          </View>
          <If when={workspacesOpen()}>
            <View class="gap-0.5">
              <SidebarItem
                testID="workspace-all"
                label="All workspaces"
                icon="FolderGit2"
                selected={selected().workspace === "all"}
                onPress={() => applyLibraryFilters({ workspace: "all" })}
              />
              <Each of={workspaceList()} key={(item) => item.key}>
                {(item) => (
                  <SidebarItem
                    testID={`workspace-${item().key}`}
                    label={item().label}
                    tooltip={item().key}
                    icon="FolderGit2"
                    count={item().count}
                    selected={selected().workspace === item().key}
                    onPress={() => applyLibraryFilters({ workspace: item().key })}
                  />
                )}
              </Each>
              <If when={workspaceList().length === 0}>
                <Text class="px-2 py-1.5 text-[11px] text-muted">No workspaces yet</Text>
              </If>
            </View>
          </If>
        </View>

        <View class="mt-1 gap-0.5">
          <View
            role="button"
            accessibilityLabel="Providers"
            accessibilityState={{ expanded: providersOpen() }}
            testID="section-providers"
            onPress={() => providersOpen.update((open) => !open)}
            class="h-7 flex-row items-center gap-1.5 rounded-md px-2 text-muted hover:bg-sidebar-accent"
          >
            <Icon
              name="ChevronRight"
              size={12}
              tone="muted"
              class={cn("transition-transform", providersOpen() ? "rotate-90" : "")}
            />
            <Text class="min-w-0 flex-1 truncate text-[11px] font-medium">Providers</Text>
            <Text class="shrink-0 text-[11px] tabular-nums text-muted">
              {providerList().length}
            </Text>
          </View>
          <If when={providersOpen()}>
            <View class="gap-0.5">
              <SidebarItem
                testID="provider-all"
                label="All providers"
                icon="Bot"
                selected={selected().provider === "all"}
                onPress={() => applyLibraryFilters({ provider: "all" })}
              />
              <Each of={providerList()} key={(item) => item.key}>
                {(item) => (
                  <SidebarItem
                    testID={`provider-${item().key}`}
                    label={item().key}
                    icon="Bot"
                    count={item().sessions}
                    selected={selected().provider === item().key}
                    onPress={() => applyLibraryFilters({ provider: item().key })}
                  />
                )}
              </Each>
              <If when={providerList().length === 0}>
                <Text class="px-2 py-1.5 text-[11px] text-muted">No providers yet</Text>
              </If>
            </View>
          </If>
        </View>
      </Scroll>

      <View class="shrink-0 gap-0.5 border-t border-sidebar-border p-2">
        <Each of={FOOTER_ITEMS} key={(item) => item.key}>
          {(item) => (
            <SidebarItem
              testID={`nav-${item().key}`}
              label={item().label}
              icon={item().icon}
              selected={activeNav(route()) === item().key}
              meta={item().key === "cloud" ? cloudLabel() : undefined}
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

function RouteFrame(props: { title: string; children?: JSX.Element }) {
  return (
    <View class="flex-1 min-h-0 min-w-0 flex-col bg-background">
      <RouteToolbar title={props.title} />
      <View class="flex-1 min-h-0 min-w-0">{props.children}</View>
    </View>
  );
}

function ScreenRouter() {
  const screen = () => {
    const current = route();
    switch (current.name) {
      case "library":
        return <LibraryScreen />;
      case "session":
        return <SessionScreen id={current.id} />;
      case "studio":
        return (
          <RouteFrame title={routeTitle(current)}>
            <StudioScreen source={current.source} />
          </RouteFrame>
        );
      case "shares":
        return (
          <RouteFrame title={routeTitle(current)}>
            <SharesScreen />
          </RouteFrame>
        );
      case "cloud":
        return (
          <RouteFrame title={routeTitle(current)}>
            <CloudScreen />
          </RouteFrame>
        );
      case "settings":
        return (
          <RouteFrame title={routeTitle(current)}>
            <SettingsScreen />
          </RouteFrame>
        );
    }
  };
  return <View class="flex-1 min-h-0 min-w-0 flex-col bg-background">{screen()}</View>;
}

function MainPane() {
  return <ScreenRouter />;
}

/** Native Console shell: resizable sidebar, per-workspace toolbar in each screen, and OS menus. */
export function AppShell() {
  // Load the shared cloud/sync state once at startup.
  resource(async () => loadCloudState());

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
              <MainPane />
            </ResizablePanel>
          </ResizablePanelGroup>
        </If>
        <If when={!wide()}>
          <MainPane />
          <MobileNav />
        </If>
      </View>
      <ToastHost />
      <CommandPalette />
    </View>
  );
}
