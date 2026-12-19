import { Text, View } from "nsh";
import { Command, Dialog, type CommandItem } from "nsh/base";
import { choosePaletteCommand, paletteCommands } from "./commands";
import { closePalette, paletteOpen } from "./shell-state";
import { Icon, type IconName } from "../ui/icon";

const COMMAND_ICONS: Record<string, IconName> = {
  "goto-library": "LibraryBig",
  "goto-shares": "Share2",
  "goto-cloud": "Cloud",
  "goto-settings": "Settings",
  "focus-search": "Search",
  "toggle-sidebar": "PanelLeftClose",
  "open-studio": "Clapperboard",
  "open-selected-studio": "Clapperboard",
  "restore-selected": "Undo2",
  "copy-session-id": "Copy",
  "copy-source-path": "Copy",
  "sync-now": "RefreshCw",
  "appearance-system": "Monitor",
  "appearance-light": "Sun",
  "appearance-dark": "Moon",
};

function paletteItems(): CommandItem[] {
  return paletteCommands().map((command) => ({
    id: command.id,
    label: command.label,
    group: command.group,
    keywords: command.keywords,
    shortcut: command.shortcut,
    disabled: command.disabled,
    checked: command.checked,
  }));
}

/** Native command palette over `nsh/base` Command inside an NSH Dialog. */
export function CommandPalette() {
  return (
    <Dialog
      open={paletteOpen()}
      onOpenChange={(event) => {
        if (!event.open) closePalette();
      }}
      accessibilityLabel="Command Palette"
      role="dialog"
      backdropClass="bg-ink/20"
      style={{ width: 560, maxWidth: "92%" }}
      class="overflow-hidden rounded-xl border border-rule bg-popover p-0 shadow-overlay"
    >
      <Command
        items={paletteItems()}
        autoFocus
        placeholder="Type a command…"
        accessibilityLabel="Command Palette"
        searchAccessibilityLabel="Search commands"
        class="w-full"
        searchBarClass="flex-row items-center gap-2 border-b border-rule px-3"
        searchClass="h-11 flex-1 bg-transparent text-[14px] text-ink placeholder:text-muted"
        listClass="max-h-[360px] p-1"
        groupClass="px-2 pb-1 pt-2 text-[11px] font-medium text-muted"
        separatorClass="mx-1 my-1 h-px bg-rule"
        itemClass="group h-9 flex-row items-center rounded-md px-2 focus:bg-selection disabled:opacity-40"
        searchPrefix={<Icon name="Search" size={14} tone="muted" />}
        empty={<Text class="py-6 text-center text-[13px] text-muted">No commands match.</Text>}
        onCancel={() => closePalette()}
        onSelect={(event) => choosePaletteCommand(event.id)}
        renderItem={(entry) => (
          <View testID={`palette-item-${entry.id}`} class="min-w-0 flex-1 flex-row items-center gap-2.5">
            <Icon name={COMMAND_ICONS[entry.id] ?? "Search"} size={14} tone="muted" />
            <Text class="min-w-0 flex-1 shrink truncate text-[13px] text-ink">{entry.label}</Text>
            <If when={entry.checked}>
              <Icon name="Check" size={12} tone="ink" />
            </If>
            <Text class="shrink-0 text-[11px] text-muted">{entry.shortcutLabel ?? ""}</Text>
          </View>
        )}
      />
    </Dialog>
  );
}
