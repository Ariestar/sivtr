import type { ImageAsset } from "nsh";
import { Image, token } from "nsh";

import icon_activity from "../../assets/icons/activity.svg";
import icon_arrow_down from "../../assets/icons/arrow-down.svg";
import icon_arrow_left from "../../assets/icons/arrow-left.svg";
import icon_arrow_left_right from "../../assets/icons/arrow-left-right.svg";
import icon_arrow_up from "../../assets/icons/arrow-up.svg";
import icon_arrow_up_right from "../../assets/icons/arrow-up-right.svg";
import icon_ban from "../../assets/icons/ban.svg";
import icon_book_open from "../../assets/icons/book-open.svg";
import icon_bookmark from "../../assets/icons/bookmark.svg";
import icon_bot from "../../assets/icons/bot.svg";
import icon_calendar_clock from "../../assets/icons/calendar-clock.svg";
import icon_check from "../../assets/icons/check.svg";
import icon_chevron_down from "../../assets/icons/chevron-down.svg";
import icon_chevron_left from "../../assets/icons/chevron-left.svg";
import icon_chevron_right from "../../assets/icons/chevron-right.svg";
import icon_circle_check from "../../assets/icons/circle-check.svg";
import icon_clapperboard from "../../assets/icons/clapperboard.svg";
import icon_clipboard_paste from "../../assets/icons/clipboard-paste.svg";
import icon_cloud from "../../assets/icons/cloud.svg";
import icon_cloud_download from "../../assets/icons/cloud-download.svg";
import icon_cloud_off from "../../assets/icons/cloud-off.svg";
import icon_copy from "../../assets/icons/copy.svg";
import icon_cpu from "../../assets/icons/cpu.svg";
import icon_database from "../../assets/icons/database.svg";
import icon_download from "../../assets/icons/download.svg";
import icon_eye from "../../assets/icons/eye.svg";
import icon_eye_off from "../../assets/icons/eye-off.svg";
import icon_file_stack from "../../assets/icons/file-stack.svg";
import icon_focus from "../../assets/icons/focus.svg";
import icon_folder_git_2 from "../../assets/icons/folder-git-2.svg";
import icon_git_branch from "../../assets/icons/git-branch.svg";
import icon_git_compare from "../../assets/icons/git-compare.svg";
import icon_git_fork from "../../assets/icons/git-fork.svg";
import icon_git_merge from "../../assets/icons/git-merge.svg";
import icon_grip_vertical from "../../assets/icons/grip-vertical.svg";
import icon_hard_drive from "../../assets/icons/hard-drive.svg";
import icon_hard_drive_download from "../../assets/icons/hard-drive-download.svg";
import icon_history from "../../assets/icons/history.svg";
import icon_image from "../../assets/icons/image.svg";
import icon_info from "../../assets/icons/info.svg";
import icon_key_round from "../../assets/icons/key-round.svg";
import icon_keyboard from "../../assets/icons/keyboard.svg";
import icon_layers from "../../assets/icons/layers.svg";
import icon_layout_dashboard from "../../assets/icons/layout-dashboard.svg";
import icon_library_big from "../../assets/icons/library-big.svg";
import icon_link_2 from "../../assets/icons/link-2.svg";
import icon_list_tree from "../../assets/icons/list-tree.svg";
import icon_loader_circle from "../../assets/icons/loader-circle.svg";
import icon_lock from "../../assets/icons/lock.svg";
import icon_lock_keyhole from "../../assets/icons/lock-keyhole.svg";
import icon_message_square from "../../assets/icons/message-square.svg";
import icon_monitor from "../../assets/icons/monitor.svg";
import icon_moon from "../../assets/icons/moon.svg";
import icon_panel_left_close from "../../assets/icons/panel-left-close.svg";
import icon_panel_left_open from "../../assets/icons/panel-left-open.svg";
import icon_paperclip from "../../assets/icons/paperclip.svg";
import icon_pin from "../../assets/icons/pin.svg";
import icon_play from "../../assets/icons/play.svg";
import icon_plus from "../../assets/icons/plus.svg";
import icon_redo_2 from "../../assets/icons/redo-2.svg";
import icon_refresh_cw from "../../assets/icons/refresh-cw.svg";
import icon_save from "../../assets/icons/save.svg";
import icon_scissors from "../../assets/icons/scissors.svg";
import icon_search from "../../assets/icons/search.svg";
import icon_settings from "../../assets/icons/settings.svg";
import icon_settings_2 from "../../assets/icons/settings-2.svg";
import icon_share_2 from "../../assets/icons/share-2.svg";
import icon_shield from "../../assets/icons/shield.svg";
import icon_shield_alert from "../../assets/icons/shield-alert.svg";
import icon_shield_check from "../../assets/icons/shield-check.svg";
import icon_sliders_horizontal from "../../assets/icons/sliders-horizontal.svg";
import icon_star from "../../assets/icons/star.svg";
import icon_sun from "../../assets/icons/sun.svg";
import icon_terminal from "../../assets/icons/terminal.svg";
import icon_timer from "../../assets/icons/timer.svg";
import icon_trash_2 from "../../assets/icons/trash-2.svg";
import icon_triangle_alert from "../../assets/icons/triangle-alert.svg";
import icon_undo_2 from "../../assets/icons/undo-2.svg";
import icon_unlink from "../../assets/icons/unlink.svg";
import icon_upload from "../../assets/icons/upload.svg";
import icon_x from "../../assets/icons/x.svg";

/** Lucide icons used by the console, bundled as local 24x24 stroke SVGs. */
export const ICONS = {
  "Activity": icon_activity,
  "ArrowDown": icon_arrow_down,
  "ArrowLeft": icon_arrow_left,
  "ArrowLeftRight": icon_arrow_left_right,
  "ArrowUp": icon_arrow_up,
  "ArrowUpRight": icon_arrow_up_right,
  "Ban": icon_ban,
  "BookOpen": icon_book_open,
  "Bookmark": icon_bookmark,
  "Bot": icon_bot,
  "CalendarClock": icon_calendar_clock,
  "Check": icon_check,
  "ChevronDown": icon_chevron_down,
  "ChevronLeft": icon_chevron_left,
  "ChevronRight": icon_chevron_right,
  "CheckCircle2": icon_circle_check,
  "Clapperboard": icon_clapperboard,
  "ClipboardPaste": icon_clipboard_paste,
  "Cloud": icon_cloud,
  "CloudDownload": icon_cloud_download,
  "CloudOff": icon_cloud_off,
  "Copy": icon_copy,
  "Cpu": icon_cpu,
  "Database": icon_database,
  "Download": icon_download,
  "Eye": icon_eye,
  "EyeOff": icon_eye_off,
  "FileStack": icon_file_stack,
  "Focus": icon_focus,
  "FolderGit2": icon_folder_git_2,
  "GitBranch": icon_git_branch,
  "GitCompare": icon_git_compare,
  "GitFork": icon_git_fork,
  "GitMerge": icon_git_merge,
  "GripVertical": icon_grip_vertical,
  "HardDrive": icon_hard_drive,
  "HardDriveDownload": icon_hard_drive_download,
  "History": icon_history,
  "Image": icon_image,
  "Info": icon_info,
  "KeyRound": icon_key_round,
  "Keyboard": icon_keyboard,
  "Layers": icon_layers,
  "Layers3": icon_layers,
  "LayoutDashboard": icon_layout_dashboard,
  "LibraryBig": icon_library_big,
  "Link2": icon_link_2,
  "ListTree": icon_list_tree,
  "Loader2": icon_loader_circle,
  "LoaderCircle": icon_loader_circle,
  "Lock": icon_lock,
  "LockKeyhole": icon_lock_keyhole,
  "MessageSquare": icon_message_square,
  "Monitor": icon_monitor,
  "Moon": icon_moon,
  "PanelLeftClose": icon_panel_left_close,
  "PanelLeftOpen": icon_panel_left_open,
  "Paperclip": icon_paperclip,
  "Pin": icon_pin,
  "Play": icon_play,
  "Plus": icon_plus,
  "Redo2": icon_redo_2,
  "RefreshCw": icon_refresh_cw,
  "Save": icon_save,
  "Scissors": icon_scissors,
  "Search": icon_search,
  "Settings": icon_settings,
  "Settings2": icon_settings_2,
  "Share2": icon_share_2,
  "Shield": icon_shield,
  "ShieldAlert": icon_shield_alert,
  "ShieldCheck": icon_shield_check,
  "SlidersHorizontal": icon_sliders_horizontal,
  "Star": icon_star,
  "Sun": icon_sun,
  "Terminal": icon_terminal,
  "Timer": icon_timer,
  "Trash2": icon_trash_2,
  "AlertTriangle": icon_triangle_alert,
  "TriangleAlert": icon_triangle_alert,
  "Undo2": icon_undo_2,
  "Unlink": icon_unlink,
  "Upload": icon_upload,
  "X": icon_x,
} as const;

export type IconName = keyof typeof ICONS;

export type IconTone = "muted" | "ink" | "paper" | "danger" | "verified" | "warn" | "accent-ink" | "rail-focus";

export type IconProps = {
  name: IconName;
  /** Square size in points (defaults to 14, the console's inline icon size). */
  size?: number;
  /** Theme token used as tintColor (defaults to muted). */
  tone?: IconTone;
  /** Explicit ColorValue override, for example a translucent white on the rail. */
  color?: string;
  class?: string;
  accessibilityLabel?: string;
};

/** Renders a tinted Lucide icon. NSH has no currentColor; tintColor recolors it. */
export function Icon(props: IconProps) {
  return (
    <Image
      src={ICONS[props.name]}
      class={props.class}
      accessibilityLabel={props.accessibilityLabel}
      style={{
        width: props.size ?? 14,
        height: props.size ?? 14,
        objectFit: "contain",
        tintColor: props.color ?? token(props.tone ?? "muted"),
      }}
    />
  );
}
