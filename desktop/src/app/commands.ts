import { interrupt, returnStack, returnToFocus } from './attention-state';
import { keymap, platform } from "nsh";
import type { MenuItem } from "nsh/desktop";
import {
  focusThreadSearch,
  requestContinueThread,
  requestNewThread,
  syncBusy,
  syncNow,
} from "./thread-state";
import { currentThreadId, navigate, route } from "./router";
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
  | "goto-home"
  | "goto-inbox"
  | "goto-tasks"
  | "goto-terminal"
  | "return-focus"
  | "goto-threads"
  | "goto-archive"
  | "goto-replica"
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

function openSettings(): void {
  if (route().name !== "settings") navigate({ name: "settings" });
}

export function runAppCommand(id: AppCommandId): void {
  switch (id) {
    case "goto-inbox": interrupt({ name: "inbox" }); return;
    case "goto-terminal": navigate({ name: "terminal" }); return;
    case "goto-tasks": navigate({ name: "tasks" }); return;
    case "return-focus": if (returnStack().length) returnToFocus(); return;
    case "goto-home":
      navigate({ name: "home" });
      return;
    case "goto-threads":
      navigate({ name: "threads" });
      return;
    case "goto-archive":
      navigate({ name: "threads", archived: true });
      return;
    case "goto-replica":
      navigate({ name: "replica" });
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
      if (route().name !== "threads") {
        navigate({ name: "threads" });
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
  const hasThread = current.name === "threads" && Boolean(current.threadId);
  return [
    { id: "goto-inbox", label: "Review Inbox", group: "Go", shortcut: "mod+shift+i" },
    { id: "goto-terminal", label: "Search terminal history", group: "Go", keywords: ["commands", "output", "shell"] },
    { id: "goto-tasks", label: "Go to Tasks", group: "Go" },
    { id: "return-focus", label: "Return to focus", group: "Go", shortcut: "mod+shift+backspace", disabled: !returnStack().length },
    { id: "goto-home", label: "Go to Work", group: "Go", shortcut: "mod+1", keywords: ["home", "foreground", "now"] },
    { id: "goto-threads", label: "Go to History", group: "Go", shortcut: "mod+2", keywords: ["threads", "archive", "search"] },
    { id: "goto-archive", label: "Go to Archive", group: "Go", keywords: ["archived"] },
    { id: "goto-replica", label: "Go to Replica", group: "Go", shortcut: "mod+3", keywords: ["cloud", "sync"] },
    { id: "goto-settings", label: "Go to Settings", group: "Go", shortcut: "mod+,", keywords: ["preferences", "config"] },
    { id: "focus-search", label: "Search History", group: "Work", shortcut: "mod+f", keywords: ["find", "filter", "query", "threads"] },
    { id: "new-thread", label: "New Work", group: "Work", shortcut: "mod+n", keywords: ["create", "thread", "compose"] },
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
  "mod+shift+i": () => interrupt({name:'inbox'}),
  "mod+shift+backspace": () => { if (returnStack().length) returnToFocus(); },
  "mod+k": () => openPalette(),
  "mod+f": () => runAppCommand("focus-search"),
  "mod+b": () => runAppCommand("toggle-sidebar"),
  "mod+,": () => runAppCommand("goto-settings"),
  "mod+n": () => runAppCommand("new-thread"),
  "mod+shift+s": () => runAppCommand("sync-now"),
  "mod+1": () => runAppCommand("goto-home"),
  "mod+2": () => runAppCommand("goto-threads"),
  "mod+3": () => runAppCommand("goto-replica"),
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
        label: "Now",
        shortcut: "mod+1",
        onSelect: () => runAppCommand("goto-home"),
      },
      {
        label: "All Threads",
        shortcut: "mod+2",
        onSelect: () => runAppCommand("goto-threads"),
      },
      {
        label: "Archive",
        onSelect: () => runAppCommand("goto-archive"),
      },
      {
        label: "Replica",
        shortcut: "mod+3",
        onSelect: () => runAppCommand("goto-replica"),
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
