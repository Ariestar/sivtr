import { keymap, platform } from "nsh";
import type { MenuItem } from "nsh/desktop";
import {
  focusThreadSearch,
  requestContinueThread,
  requestNewThread,
  syncBusy,
  syncNow,
} from "./thread-state";
import { currentSpaceId, currentThreadId, navigate, route } from "./router";
import {
  appearance,
  closePalette,
  openPalette,
  setAppearance,
  sidebarOpen,
  toggleSidebar,
  type AppearanceMode,
} from "./shell-state";

export type AppCommandId =
  | "goto-threads"
  | "goto-replica"
  | "goto-space-settings"
  | "goto-settings"
  | "focus-search"
  | "toggle-sidebar"
  | "open-command-palette"
  | "new-thread"
  | "continue-thread"
  | "sync-now"
  | "appearance-system"
  | "appearance-light"
  | "appearance-dark";

export type PaletteCommand = {
  id: AppCommandId;
  label: string;
  group: string;
  keywords?: string[];
  shortcut?: string;
  disabled?: boolean;
  checked?: boolean;
};

function gotoSpaceView(view: "threads" | "replica" | "workspace-settings"): void {
  const current = route();
  const spaceId = currentSpaceId();
  const threadId = current.name === "space" ? current.threadId : undefined;
  const tab = current.name === "space" ? current.tab : undefined;
  navigate({
    name: "space",
    spaceId,
    view,
    threadId: view === "threads" ? threadId : undefined,
    tab: view === "threads" ? tab : undefined,
  });
}

function openSettings(): void {
  if (route().name !== "settings") navigate({ name: "settings" });
}

export function runAppCommand(id: AppCommandId): void {
  switch (id) {
    case "goto-threads":
      gotoSpaceView("threads");
      return;
    case "goto-replica":
      gotoSpaceView("replica");
      return;
    case "goto-space-settings":
      gotoSpaceView("workspace-settings");
      return;
    case "goto-settings":
      openSettings();
      return;
    case "focus-search":
      focusThreadSearch();
      return;
    case "toggle-sidebar":
      toggleSidebar();
      return;
    case "open-command-palette":
      openPalette();
      return;
    case "new-thread": {
      const current = route();
      if (current.name !== "space" || (current.view ?? "threads") !== "threads") {
        navigate({ name: "space", spaceId: currentSpaceId(), view: "threads" });
      }
      requestNewThread();
      return;
    }
    case "continue-thread":
      requestContinueThread();
      return;
    case "sync-now":
      void syncNow("both");
      return;
    case "appearance-system":
      setAppearance("system");
      return;
    case "appearance-light":
      setAppearance("light");
      return;
    case "appearance-dark":
      setAppearance("dark");
      return;
  }
}

/** Commands shown in the native command palette, in section order. */
export function paletteCommands(): PaletteCommand[] {
  const current = route();
  const hasThread = current.name === "space" && Boolean(current.threadId);
  return [
    { id: "goto-threads", label: "Go to Threads", group: "Go", shortcut: "mod+1", keywords: ["home", "workspaces"] },
    { id: "goto-replica", label: "Go to Replica", group: "Go", shortcut: "mod+2", keywords: ["cloud", "sync"] },
    { id: "goto-space-settings", label: "Go to Policy & keys", group: "Go", shortcut: "mod+3", keywords: ["members", "retention", "keys"] },
    { id: "goto-settings", label: "Go to Settings", group: "Go", shortcut: "mod+,", keywords: ["preferences", "config"] },
    { id: "focus-search", label: "Search Threads", group: "Threads", shortcut: "mod+f", keywords: ["find", "filter", "query"] },
    { id: "new-thread", label: "New Thread", group: "Threads", shortcut: "mod+n", keywords: ["create", "compose"] },
    {
      id: "continue-thread",
      label: "Continue Thread",
      group: "Threads",
      disabled: !hasThread,
      keywords: ["resume", "replay", "run", "acp"],
    },
    { id: "toggle-sidebar", label: "Toggle Sidebar", group: "View", shortcut: "mod+b", keywords: ["sidebar", "navigation"] },
    {
      id: "sync-now",
      label: "Sync Now",
      group: "Replica",
      shortcut: "mod+shift+s",
      disabled: syncBusy(),
      keywords: ["node", "replica", "upload", "download"],
    },
    {
      id: "appearance-system",
      label: "System Appearance",
      group: "Appearance",
      checked: appearance() === "system",
    },
    {
      id: "appearance-light",
      label: "Light Appearance",
      group: "Appearance",
      checked: appearance() === "light",
    },
    {
      id: "appearance-dark",
      label: "Dark Appearance",
      group: "Appearance",
      checked: appearance() === "dark",
    },
  ];
}

/** Execute a palette selection and close the palette. */
export function choosePaletteCommand(id: string): void {
  closePalette();
  const command = paletteCommands().find((item) => item.id === id);
  if (!command || command.disabled) return;
  runAppCommand(command.id);
}

export const APP_SHORTCUTS: Record<string, () => void> = {
  "mod+k": () => openPalette(),
  "mod+f": () => runAppCommand("focus-search"),
  "mod+b": () => runAppCommand("toggle-sidebar"),
  "mod+,": () => runAppCommand("goto-settings"),
  "mod+n": () => runAppCommand("new-thread"),
  "mod+shift+s": () => runAppCommand("sync-now"),
  "mod+1": () => runAppCommand("goto-threads"),
  "mod+2": () => runAppCommand("goto-replica"),
  "mod+3": () => runAppCommand("goto-space-settings"),
};

export function shortcutLabel(keystroke: string): string {
  try {
    return keymap.label(keystroke);
  } catch {
    return keystroke;
  }
}

/** Native application menu; reactive values are read by the menu effect. */
export function applicationMenuItems(): (MenuItem | null | undefined | false)[] {
  const currentAppearance = appearance();
  const isMac = platform.os === "macos";
  const hasThread = currentThreadId() !== undefined;
  void currentThreadId();

  const appMenu: MenuItem = {
    label: "sivtr",
    submenu: [
      { role: "about" },
      { type: "separator" },
      {
        label: "Settings…",
        shortcut: "mod+,",
        onSelect: () => runAppCommand("goto-settings"),
      },
      { type: "separator" },
      { role: "hide" },
      { role: "hideOthers" },
      { role: "showAll" },
      { type: "separator" },
      { role: "quit" },
    ],
  };

  const fileMenu: MenuItem = {
    label: "File",
    submenu: [
      {
        label: "New Thread",
        shortcut: "mod+n",
        onSelect: () => runAppCommand("new-thread"),
      },
      {
        label: "Command Palette…",
        shortcut: "mod+k",
        onSelect: () => runAppCommand("open-command-palette"),
      },
      {
        label: "Search Threads…",
        shortcut: "mod+f",
        onSelect: () => runAppCommand("focus-search"),
      },
      { type: "separator" },
      {
        label: "Sync Now",
        shortcut: "mod+shift+s",
        disabled: syncBusy(),
        onSelect: () => runAppCommand("sync-now"),
      },
      { type: "separator" },
      ...(isMac
        ? []
        : [
            {
              label: "Settings…",
              shortcut: "mod+,",
              onSelect: () => runAppCommand("goto-settings"),
            },
            { type: "separator" as const },
            { role: "quit" as const },
          ]),
    ],
  };

  const editMenu: MenuItem = {
    label: "Edit",
    submenu: [
      { role: "undo" },
      { role: "redo" },
      { type: "separator" },
      { role: "cut" },
      { role: "copy" },
      { role: "paste" },
      { role: "selectAll" },
    ],
  };

  const viewMenu: MenuItem = {
    label: "View",
    submenu: [
      {
        label: "Toggle Sidebar",
        shortcut: "mod+b",
        checked: sidebarOpen(),
        onSelect: () => runAppCommand("toggle-sidebar"),
      },
      { type: "separator" },
      {
        label: "Threads",
        shortcut: "mod+1",
        onSelect: () => runAppCommand("goto-threads"),
      },
      {
        label: "Space Replica",
        shortcut: "mod+2",
        onSelect: () => runAppCommand("goto-replica"),
      },
      {
        label: "Space Settings",
        shortcut: "mod+3",
        onSelect: () => runAppCommand("goto-space-settings"),
      },
      { type: "separator" },
      {
        label: "Appearance",
        submenu: [
          {
            label: "System",
            checked: currentAppearance === "system",
            onSelect: () => setAppearance("system"),
          },
          {
            label: "Light",
            checked: currentAppearance === "light",
            onSelect: () => setAppearance("light"),
          },
          {
            label: "Dark",
            checked: currentAppearance === "dark",
            onSelect: () => setAppearance("dark"),
          },
        ],
      },
    ],
  };

  const threadMenu: MenuItem = {
    label: "Thread",
    submenu: [
      {
        label: "New Thread",
        shortcut: "mod+n",
        onSelect: () => runAppCommand("new-thread"),
      },
      {
        label: "Continue Thread…",
        disabled: !hasThread,
        onSelect: () => runAppCommand("continue-thread"),
      },
      { type: "separator" },
      {
        label: "Search Threads",
        shortcut: "mod+f",
        onSelect: () => runAppCommand("focus-search"),
      },
    ],
  };

  const windowMenu: MenuItem = {
    label: "Window",
    submenu: [
      { role: "minimize" },
      { role: "zoom" },
      { role: "toggleFullScreen" },
      { type: "separator" },
      { role: "close" },
    ],
  };

  return isMac
    ? [appMenu, fileMenu, editMenu, viewMenu, threadMenu, windowMenu]
    : [fileMenu, editMenu, viewMenu, threadMenu, windowMenu];
}
