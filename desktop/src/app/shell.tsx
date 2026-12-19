import { resource, Scroll, setColorScheme, signal, Text, View, windowSize } from "nsh";
import { Tooltip } from "nsh/base";
import { cloudPending, cloudState, loadCloudState, syncBusy, syncNowFromShell } from "./cloud-state";
import {
  activeNav,
  isNavActive,
  navigate,
  navTarget,
  route,
  routeTitle,
  type AppRoute,
  type NavKey,
} from "./router";
import { Button, IconButton } from "../ui/button";
import { Icon, type IconName, type IconTone } from "../ui/icon";
import { ToastHost } from "../ui/toast";
import { cn } from "../lib/utils";
import { OverviewScreen } from "../screens/overview";
import { LibraryScreen } from "../screens/library";
import { SessionScreen } from "../screens/session";
import { StudioScreen } from "../screens/studio";
import { SharesScreen } from "../screens/shares";
import { CloudScreen } from "../screens/cloud";
import { SettingsScreen } from "../screens/settings";

type NavItem = {
  key: NavKey;
  label: string;
  icon: IconName;
};

const NAV_ITEMS: NavItem[] = [
  { key: "overview", label: "Overview", icon: "LayoutDashboard" },
  { key: "library", label: "Library", icon: "LibraryBig" },
  { key: "studio", label: "Studio", icon: "Clapperboard" },
  { key: "shares", label: "Shares", icon: "Share2" },
  { key: "cloud", label: "Cloud", icon: "Cloud" },
  { key: "settings", label: "Settings", icon: "Settings" },
];

function tooltipBubble(text: string, placement: "bottom" | "right") {
  return (
    <Tooltip placement={placement} class="rounded-sm border border-rule bg-card px-2 py-1 shadow-overlay">
      <Text class="text-[11px] text-ink">{text}</Text>
    </Tooltip>
  );
}

function Sidebar() {
  const generation = () => cloudState()?.status?.generation ?? "—";
  const trustItems = (): { icon: IconName; label: string; target: AppRoute }[] => [
    { icon: "KeyRound", label: "Managed key", target: { name: "settings" } },
    { icon: "Database", label: "Server decrypt", target: { name: "settings" } },
    { icon: "GitBranch", label: `Generation ${generation()}`, target: { name: "cloud" } },
  ];
  return (
    <View
      class="w-[208px] shrink-0 flex-col border-r border-rule bg-rail"
      accessibilityLabel="Primary navigation"
      role="navigation"
    >
      <View class="h-12 shrink-0 flex-row items-center justify-between border-b border-white/10 px-4">
        <View
          class="flex-row items-center gap-2 rounded-sm active:opacity-70"
          accessibilityLabel="sivtr home"
          onPress={() => navigate({ name: "overview" })}
        >
          <View class="h-5 w-5 items-center justify-center rounded-sm border border-white/30">
            <Text class="font-mono text-[10px] font-semibold text-white">S</Text>
          </View>
          <Text class="text-sm font-semibold text-white">sivtr</Text>
        </View>
      </View>

      <View class="flex-1 gap-0.5 p-2">
        <Each of={NAV_ITEMS} key={(item) => item.key}>
          {(item) => (
            <View
              testID={`nav-${item().key}`}
              accessibilityLabel={item().label}
              accessibilityState={{ selected: isNavActive(route(), item().key) }}
              tooltip={tooltipBubble(item().label, "right")}
              onPress={() => navigate(navTarget(item().key))}
              class={cn(
                "h-8 flex-row items-center gap-2.5 rounded-md px-2.5 text-xs transition-colors active:opacity-80",
                isNavActive(route(), item().key)
                  ? "bg-white/10 text-white"
                  : "text-white/65 hover:bg-white/5 hover:text-white",
              )}
            >
              <Icon
                name={item().icon}
                size={14}
                color={isNavActive(route(), item().key) ? "#FFFFFF" : "#FFFFFFA6"}
              />
              <Text class="text-xs">{item().label}</Text>
            </View>
          )}
        </Each>
      </View>

      <View class="shrink-0 flex-row items-center justify-around border-t border-white/10 px-2 py-3">
        <Each of={trustItems()} key={(item) => item.label}>
          {(item) => (
            <View
              accessibilityLabel={item().label}
              tooltip={tooltipBubble(item().label, "right")}
              onPress={() => navigate(item().target)}
              class="rounded-sm p-1.5 hover:bg-white/5 active:opacity-70"
            >
              <Icon name={item().icon} size={14} color="#FFFFFF73" />
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}

function MobileNav() {
  return (
    <Scroll
      horizontal
      class="h-10 shrink-0 border-t border-rule bg-card"
      contentClass="h-10 flex-row items-center gap-1 px-2"
      accessibilityLabel="Mobile navigation"
    >
      <Each of={NAV_ITEMS} key={(item) => item.key}>
        {(item) => (
          <View
            testID={`mobile-nav-${item().key}`}
            accessibilityLabel={item().label}
            accessibilityState={{ selected: isNavActive(route(), item().key) }}
            tooltip={tooltipBubble(item().label, "bottom")}
            onPress={() => navigate(navTarget(item().key))}
            class={cn(
              "h-8 w-9 shrink-0 items-center justify-center rounded-sm active:opacity-80",
              isNavActive(route(), item().key) ? "bg-ink" : "",
            )}
          >
            <Icon
              name={item().icon}
              size={16}
              tone={isNavActive(route(), item().key) ? "paper" : "muted"}
            />
          </View>
        )}
      </Each>
    </Scroll>
  );
}

function ThemeToggle() {
  const appearance = signal<"system" | "light" | "dark">("system");
  const icon = (): IconName =>
    appearance() === "system" ? "Monitor" : appearance() === "dark" ? "Moon" : "Sun";
  const label = () => `Theme: ${appearance()}`;
  function cycle() {
    const next = appearance() === "system" ? "light" : appearance() === "light" ? "dark" : "system";
    appearance.set(next);
    setColorScheme(next);
  }
  return (
    <IconButton
      icon={icon()}
      label={label()}
      variant="outline"
      onPress={cycle}
      testID="theme-toggle"
    />
  );
}

function CloudChip() {
  const status = () => cloudState()?.status ?? null;
  const label = () => {
    const enrichment = cloudState();
    if (enrichment === undefined) return "checking cloud";
    if (!enrichment.available) return "cloud unavailable";
    const current = status();
    if (!current) return "local only";
    const pending = cloudPending(current);
    return pending > 0 ? `${pending} pending` : "in sync";
  };
  const pending = () => cloudPending(status());
  const tone = (): IconTone => {
    if (!status()) return "muted";
    return pending() > 0 ? "warn" : "verified";
  };
  const chipClass = () => {
    if (!status()) return "border-rule bg-surface text-muted";
    return pending() > 0
      ? "border-warn/30 bg-warn/5 text-warn"
      : "border-verified/30 bg-verified/5 text-verified";
  };
  const icon = (): IconName => {
    const enrichment = cloudState();
    if (enrichment === undefined || !enrichment.available || enrichment.status) return "Cloud";
    return "HardDrive";
  };
  const details = () => status()?.remote ?? label();
  return (
    <View
      testID="cloud-chip"
      role="link"
      accessibilityLabel={`Cloud status: ${label()}. Open cloud`}
      tooltip={tooltipBubble(details(), "bottom")}
      onPress={() => navigate({ name: "cloud" })}
      class={cn(
        "h-6 min-w-0 max-w-[160px] shrink flex-row items-center gap-1.5 rounded-sm border px-2 transition-colors hover:border-ink/30 sm:max-w-[220px]",
        chipClass(),
      )}
    >
      <Icon name={icon()} size={12} tone={tone()} />
      <Text class="min-w-0 shrink truncate font-mono text-[10px] uppercase leading-4 tracking-[0.06em]">
        {label()}
      </Text>
    </View>
  );
}

function Header() {
  const wide = () => windowSize().width >= 768;
  return (
    <View class="shrink-0 border-b border-rule bg-card">
      <View class="h-12 flex-row items-center gap-2 px-3 md:px-4">
        <Text class="shrink-0 text-sm font-semibold text-ink">{routeTitle(route())}</Text>
        <CloudChip />
        <View class="ml-auto shrink-0 flex-row items-center gap-1.5">
          <ThemeToggle />
          <Button
            variant="primary"
            disabled={syncBusy()}
            busy={syncBusy()}
            accessibilityLabel="Sync now"
            onPress={() => {
              void syncNowFromShell();
            }}
            testID="sync-button"
          >
            <Icon
              name="RefreshCw"
              size={14}
              tone="accent-ink"
              class={syncBusy() ? "animate-spin" : undefined}
            />
            <Text class="text-xs font-medium">Sync</Text>
          </Button>
        </View>
      </View>
      <If when={!wide()}>
        <MobileNav />
      </If>
    </View>
  );
}

function ScreenRouter() {
  const screen = () => {
    const current = route();
    switch (current.name) {
      case "overview":
        return <OverviewScreen />;
      case "library":
        return <LibraryScreen workspace={current.workspace} provider={current.provider} />;
      case "session":
        return <SessionScreen id={current.id} />;
      case "studio":
        return <StudioScreen source={current.source} />;
      case "shares":
        return <SharesScreen />;
      case "cloud":
        return <CloudScreen />;
      case "settings":
        return <SettingsScreen />;
    }
  };
  return <View class="flex-1 min-h-0 min-w-0">{screen()}</View>;
}

/** Continuous Console shell: black 208px rail, 48px header, native screen host. */
export function AppShell() {
  // Load the shared cloud chip state once at startup.
  resource(async () => loadCloudState());

  return (
    <View class="flex-1 min-h-0 min-w-0 bg-paper">
      <View
        class={cn(
          "flex-1 min-h-0 min-w-0",
          windowSize().width >= 768 ? "flex flex-row" : "flex flex-col",
        )}
      >
        <If when={windowSize().width >= 768}>
          <Sidebar />
        </If>
        <View class="flex-1 min-h-0 min-w-0 flex-col">
          <Header />
          <View class="flex-1 min-h-0 min-w-0">
            <ScreenRouter />
          </View>
        </View>
      </View>
      <ToastHost />
    </View>
  );
}

export function activeNavKey(current: AppRoute): NavKey {
  return activeNav(current);
}
