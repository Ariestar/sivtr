import { keymap, platform } from "nsh";
import type { MenuItem } from "nsh/desktop";
import { syncBusy, syncNowFromShell } from "./cloud-state";
import {
  activeSessionId,
  focusLibrarySearch,
  librarySessions,
  selectedLibrarySession,
  selectedLibrarySessionId,
} from "./library-state";
import { restoreLibrarySession } from "../console/session-actions";
import { navigate, route } from "./router";
import {
  appearance,
  closePalette,
  openPalette,
  setAppearance,
  sidebarOpen,
  toggleSidebar,
  type AppearanceMode,
} from "./shell-state";
import { copyText } from "../console/clipboard";
import { errorTextOr } from "../console/common";
import { toast } from "../ui/toast";

export type AppCommandId =
  | "goto-library"
  | "goto-shares"
  | "goto-cloud"
  | "goto-settings"
  | "focus-search"
  | "toggle-sidebar"
  | "open-command-palette"
  | "open-studio"
  | "open-selected-studio"
  | "restore-selected"
  | "copy-session-id"
  | "copy-source-path"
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

function commandTargetSession() {
  const current = route();
  if (current.name === "session") {
    return librarySessions().find((session) => session.id === current.id) ?? null;
  }
  return selectedLibrarySession();
}

function sessionActionsAvailable(): boolean {
  return commandTargetSession() !== null || selectedLibrarySessionId() !== null;
}

function copyTargetSessionId(): string | null {
  const current = route();
  if (current.name === "session") return current.id;
  if (current.name === "library") return selectedLibrarySessionId();
  return null;
}

function goLibrary(): void {
  if (route().name === "library") return;
  navigate({ name: "library" });
}

function focusSearch(): void {
  if (route().name !== "library") navigate({ name: "library" });
  focusLibrarySearch();
}

function openSelectedInStudio(): void {
  const id = activeSessionId();
  if (!id) {
    toast.info("Select a session first");
    return;
  }
  navigate({ name: "studio", source: id });
}

function restoreSelected(): void {
  const session = commandTargetSession();
  if (!session || session.libraryState === "active") return;
  void restoreLibrarySession(session).catch((error) => {
    toast.error(errorTextOr(error, "Restore failed"));
  });
}

function copySelectedId(): void {
  const session = commandTargetSession();
  const id = session?.id ?? copyTargetSessionId();
  if (!id) return;
  void copyText(id, "Session ID copied");
}

function copySelectedSourcePath(): void {
  const session = commandTargetSession();
  if (!session) return;
  void copyText(session.sourcePath, "Source path copied");
}

function setAppearanceCommand(mode: AppearanceMode): void {
  setAppearance(mode);
}

export function runAppCommand(id: AppCommandId): void {
  switch (id) {
    case "goto-library":
      goLibrary();
      return;
    case "goto-shares":
      if (route().name !== "shares") navigate({ name: "shares" });
      return;
    case "goto-cloud":
      if (route().name !== "cloud") navigate({ name: "cloud" });
      return;
    case "goto-settings":
      if (route().name !== "settings") navigate({ name: "settings" });
      return;
    case "focus-search":
      focusSearch();
      return;
    case "toggle-sidebar":
      toggleSidebar();
      return;
    case "open-command-palette":
      openPalette();
      return;
    case "open-studio":
      navigate({ name: "studio" });
      return;
    case "open-selected-studio":
      openSelectedInStudio();
      return;
    case "restore-selected":
      restoreSelected();
      return;
    case "copy-session-id":
      copySelectedId();
      return;
    case "copy-source-path":
      copySelectedSourcePath();
      return;
    case "sync-now":
      void syncNowFromShell();
      return;
    case "appearance-system":
      setAppearanceCommand("system");
      return;
    case "appearance-light":
      setAppearanceCommand("light");
      return;
    case "appearance-dark":
      setAppearanceCommand("dark");
      return;
  }
}

/** Commands shown in the native command palette, in section order. */
export function paletteCommands(): PaletteCommand[] {
  const session = commandTargetSession();
  const canOpenStudio = activeSessionId() !== null;
  const canSession = sessionActionsAvailable();
  const canRestore = session !== null && session.libraryState !== "active";
  return [
    { id: "goto-library", label: "Go to Library", group: "Go", shortcut: "mod+1", keywords: ["sessions", "home"] },
    { id: "goto-shares", label: "Go to Shares", group: "Go", shortcut: "mod+2", keywords: ["links", "sharing"] },
    { id: "goto-cloud", label: "Go to Cloud", group: "Go", shortcut: "mod+3", keywords: ["sync", "remote"] },
    { id: "goto-settings", label: "Go to Settings", group: "Go", shortcut: "mod+,", keywords: ["preferences", "config"] },
    { id: "focus-search", label: "Search Library", group: "Library", shortcut: "mod+f", keywords: ["find", "filter", "query"] },
    { id: "toggle-sidebar", label: "Toggle Sidebar", group: "View", shortcut: "mod+b", keywords: ["sidebar", "navigation"] },
    { id: "open-studio", label: "Open Studio", group: "Studio", keywords: ["edit", "workbench"] },
    {
      id: "open-selected-studio",
      label: "Open Selected in Studio",
      group: "Studio",
      shortcut: "mod+e",
      disabled: !canOpenStudio,
      keywords: ["edit", "session"],
    },
    {
      id: "restore-selected",
      label: "Restore Selected Session",
      group: "Session",
      disabled: !canRestore,
      keywords: ["archive", "trash"],
    },
    {
      id: "copy-session-id",
      label: "Copy Session ID",
      group: "Session",
      disabled: !canSession,
    },
    {
      id: "copy-source-path",
      label: "Copy Source Path",
      group: "Session",
      disabled: !canSession,
    },
    {
      id: "sync-now",
      label: "Sync Now",
      group: "Cloud",
      shortcut: "mod+shift+s",
      disabled: syncBusy(),
      keywords: ["upload", "download"],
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
  "mod+e": () => runAppCommand("open-selected-studio"),
  "mod+shift+s": () => runAppCommand("sync-now"),
  "mod+1": () => runAppCommand("goto-library"),
  "mod+2": () => runAppCommand("goto-shares"),
  "mod+3": () => runAppCommand("goto-cloud"),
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
  const session = commandTargetSession();
  const canOpenStudio = activeSessionId() !== null;
  const canSession = session !== null || copyTargetSessionId() !== null;
  const canRestore = session !== null && session.libraryState !== "active";
  const currentAppearance = appearance();
  const isMac = platform.os === "macos";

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
        label: "Command Palette…",
        shortcut: "mod+k",
        onSelect: () => runAppCommand("open-command-palette"),
      },
      {
        label: "Search Library…",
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
        label: "Go to Library",
        shortcut: "mod+1",
        onSelect: () => runAppCommand("goto-library"),
      },
      {
        label: "Go to Shares",
        shortcut: "mod+2",
        onSelect: () => runAppCommand("goto-shares"),
      },
      {
        label: "Go to Cloud",
        shortcut: "mod+3",
        onSelect: () => runAppCommand("goto-cloud"),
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

  const sessionMenu: MenuItem = {
    label: "Session",
    submenu: [
      {
        label: "Open Studio",
        onSelect: () => runAppCommand("open-studio"),
      },
      {
        label: "Open Selected in Studio",
        shortcut: "mod+e",
        disabled: !canOpenStudio,
        onSelect: () => runAppCommand("open-selected-studio"),
      },
      { type: "separator" },
      {
        label: "Restore Selected Session",
        disabled: !canRestore,
        onSelect: () => runAppCommand("restore-selected"),
      },
      { type: "separator" },
      {
        label: "Copy Session ID",
        disabled: !canSession,
        onSelect: () => runAppCommand("copy-session-id"),
      },
      {
        label: "Copy Source Path",
        disabled: !canSession,
        onSelect: () => runAppCommand("copy-source-path"),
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
    ? [appMenu, fileMenu, editMenu, viewMenu, sessionMenu, windowMenu]
    : [fileMenu, editMenu, viewMenu, sessionMenu, windowMenu];
}
