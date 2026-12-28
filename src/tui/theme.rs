//! Shared TUI palette — single source for every color.
//!
//! The active palette lives in a thread-local so existing accessor call
//! sites (`accent()`, `focus_row()`, …) stay unchanged while the palette is
//! chosen at TUI startup and swapped at runtime when the terminal background
//! changes.
//!
//! Light/dark follows the terminal the TUI paints on (`COLORFGBG`, then the
//! Windows console color table, then desktop appearance on macOS/Linux). RGB
//! vs ANSI rendering is decided by the terminal's truecolor advertisement.
//! Agent label colors live in a single table, [`provider_colors`]: one row
//! per agent holding all four palette variants.

use ratatui::prelude::{Color, Modifier, Style};
use sivtr_core::agents::AgentProvider;
use sivtr_core::config::ThemeMode;
use std::cell::Cell;
use std::time::Duration;

/// How often the event loop re-checks the terminal background in auto mode.
pub(crate) const AUTO_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Which of the four color schemes is active. Chrome colors and agent label
/// colors are selected from this together, so a single `ACTIVE` cell drives
/// both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteMode {
    Dark,
    Light,
    Ansi,
    AnsiLight,
}

/// One palette: chrome, text, selection, and markdown colors for a scheme.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Theme {
    pub(crate) mode: PaletteMode,
    pub(crate) accent: Color,
    pub(crate) muted: Color,
    pub(crate) dim: Color,
    pub(crate) local_origin: Color,
    pub(crate) remote_origin: Color,
    pub(crate) focus_bg: Color,
    pub(crate) selected_bg: Color,
    pub(crate) selected_fg: Color,
    pub(crate) range_fg: Color,
    pub(crate) title_active: Color,
    pub(crate) muted_text: Color,
    pub(crate) key_hint: Color,
    pub(crate) footer: Color,
    pub(crate) failure: Color,
    pub(crate) code: Color,
    pub(crate) link: Color,
    pub(crate) quote: Color,
    pub(crate) success: Color,
}

/// The four agent-label colors for one provider, one per palette. Chosen by
/// hand so light and ANSI terminals get readable, non-RGB variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ProviderColors {
    pub(crate) dark: Color,
    pub(crate) light: Color,
    pub(crate) ansi: Color,
    pub(crate) ansi_light: Color,
}

/// One row per agent: the four curated label colors, selected by the active
/// palette. Exhaustive by construction — adding a provider to `AgentProvider`
/// makes the compiler demand its row here.
pub(crate) fn provider_colors(provider: &AgentProvider) -> ProviderColors {
    match provider.as_str() {
        "codex" => ProviderColors {
            dark: Color::Rgb(129, 140, 248), // indigo-400
            light: Color::Rgb(79, 70, 229),  // indigo-600
            ansi: Color::Blue,
            ansi_light: Color::Blue,
        },
        "claude" => ProviderColors {
            dark: Color::Rgb(251, 146, 60), // orange-400
            light: Color::Rgb(234, 88, 12), // orange-600
            ansi: Color::Yellow,
            ansi_light: Color::Red,
        },
        "cursor" => ProviderColors {
            dark: Color::Rgb(167, 139, 250), // violet-400
            light: Color::Rgb(124, 58, 237), // violet-600
            ansi: Color::Magenta,
            ansi_light: Color::Magenta,
        },
        "dsh" => ProviderColors {
            dark: Color::Rgb(77, 107, 254), // DeepSeek blue
            light: Color::Rgb(37, 62, 217), // deeper DeepSeek blue
            ansi: Color::Blue,
            ansi_light: Color::Blue,
        },
        "opencode" => ProviderColors {
            dark: Color::Rgb(45, 212, 191),  // teal-400
            light: Color::Rgb(13, 148, 136), // teal-600
            ansi: Color::Cyan,
            ansi_light: Color::Blue,
        },
        "openclaw" => ProviderColors {
            dark: Color::Rgb(248, 113, 113), // red-400
            light: Color::Rgb(220, 38, 38),  // red-600
            ansi: Color::Red,
            ansi_light: Color::Red,
        },
        "hermes" => ProviderColors {
            dark: Color::Rgb(250, 204, 21), // yellow-400
            light: Color::Rgb(161, 98, 7),  // yellow-700
            ansi: Color::LightYellow,
            ansi_light: Color::DarkGray,
        },
        "grok" => ProviderColors {
            dark: Color::Rgb(244, 114, 182), // pink-400
            light: Color::Rgb(219, 39, 119), // pink-600
            ansi: Color::LightMagenta,
            ansi_light: Color::DarkGray,
        },
        "pi" => ProviderColors {
            dark: Color::Rgb(74, 222, 128), // green-400
            light: Color::Rgb(22, 163, 74), // green-600
            ansi: Color::Green,
            ansi_light: Color::Blue,
        },
        "qoder" => ProviderColors {
            dark: Color::Rgb(34, 211, 238), // cyan-400
            light: Color::Rgb(8, 145, 178), // cyan-600
            ansi: Color::LightCyan,
            ansi_light: Color::Blue,
        },
        "qoder-cn" => ProviderColors {
            dark: Color::Rgb(125, 211, 252), // sky-300
            light: Color::Rgb(3, 105, 161),  // sky-600
            ansi: Color::LightCyan,
            ansi_light: Color::Blue,
        },
        "gemini" => ProviderColors {
            dark: Color::Rgb(96, 165, 250), // blue-400
            light: Color::Rgb(37, 99, 235), // blue-600
            ansi: Color::LightBlue,
            ansi_light: Color::Blue,
        },
        "goose" => ProviderColors {
            dark: Color::Rgb(251, 191, 36), // amber-400
            light: Color::Rgb(217, 119, 6), // amber-600
            ansi: Color::LightYellow,
            ansi_light: Color::Red,
        },
        "qwen" => ProviderColors {
            dark: Color::Rgb(232, 121, 249), // fuchsia-400
            light: Color::Rgb(192, 38, 211), // fuchsia-600
            ansi: Color::LightMagenta,
            ansi_light: Color::Magenta,
        },
        "zcode" => ProviderColors {
            dark: Color::Rgb(163, 230, 53), // lime-400
            light: Color::Rgb(63, 98, 18),  // lime-800
            ansi: Color::LightGreen,
            ansi_light: Color::DarkGray,
        },
        unknown => {
            let slot = AgentProvider::all()
                .iter()
                .position(|spec| spec.provider.as_str() == unknown)
                .map(|index| index as u8)
                .unwrap_or_else(|| {
                    unknown
                        .bytes()
                        .fold(0_u8, |acc, byte| acc.wrapping_mul(31).wrapping_add(byte))
                });
            ProviderColors {
                dark: Color::Rgb(16_u8.wrapping_add(slot), 130, 220),
                light: Color::Rgb(16_u8.wrapping_add(slot), 80, 150),
                ansi: Color::White,
                ansi_light: Color::DarkGray,
            }
        }
    }
}

impl Theme {
    /// Dark-background palette (the default).
    pub(crate) const fn dark() -> Self {
        Self {
            mode: PaletteMode::Dark,
            accent: Color::Rgb(56, 189, 248),         // sky-400
            muted: Color::Rgb(100, 116, 139),         // slate-500
            dim: Color::Rgb(71, 85, 105),             // slate-600
            local_origin: Color::Rgb(52, 211, 153),   // emerald-400
            remote_origin: Color::Rgb(244, 114, 182), // pink-400
            focus_bg: Color::Rgb(15, 23, 42),         // slate-900 (veil tint)
            selected_bg: Color::Rgb(51, 65, 85),      // slate-700
            selected_fg: Color::Rgb(226, 232, 240),   // slate-200
            range_fg: Color::Rgb(251, 191, 36),       // amber-400
            title_active: Color::Rgb(224, 242, 254),  // sky-100
            muted_text: Color::Rgb(203, 213, 225),    // slate-300
            key_hint: Color::Rgb(125, 211, 252),      // sky-300
            footer: Color::Rgb(148, 163, 184),        // slate-400
            failure: Color::Rgb(248, 113, 113),       // red-400
            code: Color::Rgb(148, 163, 184),          // slate-400
            link: Color::Rgb(125, 211, 252),          // sky-300
            quote: Color::Rgb(52, 211, 153),          // emerald-400
            success: Color::Rgb(74, 222, 128),        // green-400
        }
    }

    /// Light-background palette (darker variants of the same hues).
    pub(crate) const fn light() -> Self {
        Self {
            mode: PaletteMode::Light,
            accent: Color::Rgb(2, 132, 199),         // sky-600
            muted: Color::Rgb(100, 116, 139),        // slate-500
            dim: Color::Rgb(148, 163, 184),          // slate-400
            local_origin: Color::Rgb(5, 150, 105),   // emerald-600
            remote_origin: Color::Rgb(219, 39, 119), // pink-600
            focus_bg: Color::Rgb(241, 245, 249),     // slate-100 (faint gray tint)
            selected_bg: Color::Rgb(226, 232, 240),  // slate-200
            selected_fg: Color::Rgb(51, 65, 85),     // slate-700
            range_fg: Color::Rgb(217, 119, 6),       // amber-600
            title_active: Color::Rgb(15, 23, 42),    // slate-900
            muted_text: Color::Rgb(100, 116, 139),   // slate-500
            key_hint: Color::Rgb(3, 105, 161),       // sky-700
            footer: Color::Rgb(71, 85, 105),         // slate-600
            failure: Color::Rgb(220, 38, 38),        // red-600
            code: Color::Rgb(71, 85, 105),           // slate-600
            link: Color::Rgb(3, 105, 161),           // sky-700
            quote: Color::Rgb(5, 150, 105),          // emerald-600
            success: Color::Rgb(22, 163, 74),        // green-600
        }
    }

    /// Terminal-defined palette for terminals without truecolor: ANSI 16
    /// colors render correctly everywhere, while RGB sequences may be
    /// ignored or mis-mapped by older terminals.
    pub(crate) const fn ansi() -> Self {
        Self {
            mode: PaletteMode::Ansi,
            accent: Color::Cyan,
            muted: Color::DarkGray,
            dim: Color::DarkGray,
            local_origin: Color::Green,
            remote_origin: Color::Magenta,
            focus_bg: Color::DarkGray,
            selected_bg: Color::DarkGray,
            selected_fg: Color::White,
            range_fg: Color::Yellow,
            title_active: Color::White,
            muted_text: Color::Gray,
            key_hint: Color::Cyan,
            footer: Color::Gray,
            failure: Color::Red,
            code: Color::Gray,
            link: Color::Blue,
            quote: Color::Green,
            success: Color::Green,
        }
    }

    /// Terminal-defined palette for light-background terminals without
    /// truecolor: darker ANSI colors that stay readable against a light
    /// default background (the light `Light*` variants used by [`Theme::ansi`]
    /// would wash out).
    pub(crate) const fn ansi_light() -> Self {
        Self {
            mode: PaletteMode::AnsiLight,
            accent: Color::Blue,
            muted: Color::DarkGray,
            dim: Color::DarkGray,
            local_origin: Color::Blue,
            remote_origin: Color::Magenta,
            focus_bg: Color::Gray,
            selected_bg: Color::DarkGray,
            selected_fg: Color::White,
            range_fg: Color::Blue,
            title_active: Color::Black,
            muted_text: Color::DarkGray,
            key_hint: Color::Blue,
            footer: Color::DarkGray,
            failure: Color::Red,
            code: Color::DarkGray,
            link: Color::Blue,
            quote: Color::DarkGray,
            success: Color::Blue,
        }
    }
}

thread_local! {
    static ACTIVE: Cell<Theme> = const { Cell::new(Theme::dark()) };
    static PREFERENCE: Cell<ThemeMode> = const { Cell::new(ThemeMode::Auto) };
}

/// Pick the palette for this process. The preference decides light vs dark —
/// auto follows the terminal background — and the terminal's truecolor
/// support decides RGB vs ANSI, so a forced light/dark mode still falls back
/// to the ANSI palette when `COLORTERM` is absent, instead of emitting RGB
/// sequences a non-truecolor terminal cannot render.
pub(crate) fn apply(preference: ThemeMode) {
    PREFERENCE.set(preference);
    let light = match preference {
        ThemeMode::Auto => light_from_environment(),
        ThemeMode::Dark => false,
        ThemeMode::Light => true,
    };
    let theme = if supports_truecolor() {
        if light {
            Theme::light()
        } else {
            Theme::dark()
        }
    } else if light {
        // No truecolor does not mean the terminal is dark: pick the darker
        // ANSI palette on a light background so labels stay readable.
        Theme::ansi_light()
    } else {
        Theme::ansi()
    };
    ACTIVE.set(theme);
}

/// Truecolor when the terminal advertises it: `COLORTERM=truecolor|24bit`,
/// or a `-direct` terminfo name (`xterm-direct`, …) for terminals that do
/// not export `COLORTERM` (tmux and screen often strip it).
fn supports_truecolor() -> bool {
    matches!(
        std::env::var("COLORTERM").as_deref(),
        Ok("truecolor") | Ok("24bit")
    ) || std::env::var("TERM")
        .as_deref()
        .is_ok_and(|term| term.ends_with("-direct"))
}

/// Light when the terminal the TUI paints on is light.
///
/// Windows Terminal / PowerShell is commonly dark while Windows itself stays
/// in light mode. Following `AppsUseLightTheme` then paints the light
/// palette's near-white `focus_bg` over the selected column. Prefer signals
/// from the terminal, and skip the Windows registry fallback entirely.
fn light_from_environment() -> bool {
    if let Some(light) = colorfgbg_is_light() {
        return light;
    }
    if let Some(light) = windows_console_is_light() {
        return light;
    }
    light_from_desktop_appearance()
}

fn colorfgbg_is_light() -> Option<bool> {
    parse_colorfgbg(&std::env::var("COLORFGBG").ok()?)
}

/// Whether a `COLORFGBG` value (`fg;bg`) denotes a light background.
///
/// `7` / `15` are the 16-color whites, and `10` / `11` / `14` are light bright
/// colors (bright green, yellow, cyan). 256-color backgrounds use relative
/// luminance. Unset / `default` / unparsable values are unknown so a later
/// detector can run.
fn parse_colorfgbg(value: &str) -> Option<bool> {
    let background = value.rsplit(';').next()?;
    if background.eq_ignore_ascii_case("default") {
        return None;
    }
    let index = background.parse::<u16>().ok()?;
    Some(ansi_background_is_light(index))
}

fn ansi_background_is_light(index: u16) -> bool {
    match index {
        7 | 10 | 11 | 14 | 15 => true,
        0..=15 => false,
        16..=231 => {
            let cube = (index - 16) as u8;
            const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
            rgb_is_light(
                LEVELS[(cube / 36) as usize],
                LEVELS[((cube % 36) / 6) as usize],
                LEVELS[(cube % 6) as usize],
            )
        }
        232..=255 => {
            let gray = 8 + (index as u8 - 232) * 10;
            rgb_is_light(gray, gray, gray)
        }
        _ => false,
    }
}

fn rgb_is_light(r: u8, g: u8, b: u8) -> bool {
    rgb_relative_luminance(r, g, b) > 0.5
}

fn rgb_relative_luminance(r: u8, g: u8, b: u8) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

#[cfg(windows)]
fn windows_console_is_light() -> Option<bool> {
    windows_console_background().map(|(r, g, b)| rgb_is_light(r, g, b))
}

#[cfg(not(windows))]
fn windows_console_is_light() -> Option<bool> {
    None
}

/// Read the default background from the active console, not redirected stdout.
///
/// PowerShell and ConPTY often make a child STDOUT a pipe; `CONOUT$` is the
/// screen the user is looking at. Prefer the 16-color table RGB so a light
/// Windows Terminal scheme that still uses index 0 is classified correctly.
#[cfg(windows)]
fn windows_console_background() -> Option<(u8, u8, u8)> {
    use std::ffi::OsStr;
    use std::iter;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use winapi::um::fileapi::{CreateFileW, OPEN_EXISTING};
    use winapi::um::handleapi::{CloseHandle, INVALID_HANDLE_VALUE};
    use winapi::um::processenv::GetStdHandle;
    use winapi::um::winbase::STD_OUTPUT_HANDLE;
    use winapi::um::wincon::{
        GetConsoleScreenBufferInfo, GetConsoleScreenBufferInfoEx, CONSOLE_SCREEN_BUFFER_INFO,
        CONSOLE_SCREEN_BUFFER_INFOEX,
    };
    use winapi::um::winnt::{FILE_SHARE_READ, FILE_SHARE_WRITE, GENERIC_READ, GENERIC_WRITE};

    unsafe {
        let name: Vec<u16> = OsStr::new("CONOUT$")
            .encode_wide()
            .chain(iter::once(0))
            .collect();
        let conout = CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null_mut(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        );
        let (handle, should_close) = if !conout.is_null() && conout != INVALID_HANDLE_VALUE {
            (conout, true)
        } else {
            (GetStdHandle(STD_OUTPUT_HANDLE), false)
        };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return None;
        }

        let mut info_ex: CONSOLE_SCREEN_BUFFER_INFOEX = zeroed();
        info_ex.cbSize = size_of::<CONSOLE_SCREEN_BUFFER_INFOEX>() as u32;
        let rgb = if GetConsoleScreenBufferInfoEx(handle, &mut info_ex) != 0 {
            let index = ((info_ex.wAttributes >> 4) & 0x0F) as usize;
            Some(colorref_rgb(info_ex.ColorTable[index]))
        } else {
            let mut info: CONSOLE_SCREEN_BUFFER_INFO = zeroed();
            (GetConsoleScreenBufferInfo(handle, &mut info) != 0).then(|| {
                let index = (info.wAttributes >> 4) & 0x0F;
                if matches!(index, 7 | 15) {
                    (255, 255, 255)
                } else {
                    (0, 0, 0)
                }
            })
        };

        if should_close {
            CloseHandle(handle);
        }
        rgb
    }
}

#[cfg(any(windows, test))]
fn colorref_rgb(color: u32) -> (u8, u8, u8) {
    (
        (color & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        ((color >> 16) & 0xFF) as u8,
    )
}

/// Only a positive light preference overrides the terminal's dark default.
/// Windows' registry theme describes the desktop, not the console background.
fn light_from_desktop_appearance() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{ns_string, NSUserDefaults};
        // macOS omits AppleInterfaceStyle when using the light appearance.
        NSUserDefaults::standardUserDefaults()
            .stringForKey(ns_string!("AppleInterfaceStyle"))
            .is_none_or(|style| !style.isEqualToString(ns_string!("Dark")))
    }
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        // No session bus is normal on SSH/headless terminals. The XDG portal
        // reports 0 for no preference, 1 for dark and 2 for light.
        let scheme: zbus::Result<zbus::OwnedVariant> = zbus::block_on(async {
            let reply = zbus::Connection::session()
                .await?
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.Settings"),
                    "ReadOne",
                    &("org.freedesktop.appearance", "color-scheme"),
                )
                .await?;
            reply.body().deserialize()
        });
        scheme.is_ok_and(|value| matches!(u32::try_from(value), Ok(2)))
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    {
        false
    }
}

/// Poll interval for appearance changes while the theme is in auto mode.
/// `None` when a fixed dark/light palette is active, so the event loop does
/// not wake up to re-check.
pub(crate) fn auto_interval() -> Option<Duration> {
    (PREFERENCE.get() == ThemeMode::Auto).then_some(AUTO_POLL_INTERVAL)
}

/// Re-check the terminal background and swap the palette when it changed.
/// Returns true when the next frame must be redrawn. No-op outside auto mode.
pub(crate) fn refresh_if_changed() -> bool {
    if PREFERENCE.get() != ThemeMode::Auto {
        return false;
    }
    let before = ACTIVE.get().mode;
    apply(ThemeMode::Auto);
    ACTIVE.get().mode != before
}

/// Active panel chrome (focused border / scrollbar).
pub(crate) fn accent() -> Color {
    ACTIVE.get().accent
}

/// Inactive panel chrome.
pub(crate) fn muted() -> Color {
    ACTIVE.get().muted
}

/// Dim text / empty placeholders.
pub(crate) fn dim() -> Color {
    ACTIVE.get().dim
}

/// Cursor / focus highlight on a list row or content block: a tint close to
/// the terminal background (thin-veil look, the terminal's stand-in for a
/// low-alpha overlay) that leaves the text foreground untouched.
pub(crate) fn focus_row() -> Style {
    Style::default().bg(ACTIVE.get().focus_bg)
}

/// Text-selection overlay (drag / visual-mode columns), distinct from the
/// list panes' `●`/`○` selection dots.
pub(crate) fn text_selection_row() -> Style {
    let theme = ACTIVE.get();
    Style::default().bg(theme.selected_bg).fg(theme.selected_fg)
}

/// Range selection (visual span).
pub(crate) fn range_row() -> Style {
    Style::default()
        .fg(ACTIVE.get().range_fg)
        .add_modifier(Modifier::BOLD)
}

/// Range / search-highlight foreground.
pub(crate) fn range_fg() -> Color {
    ACTIVE.get().range_fg
}

/// Agent label color for the active palette. Reads the per-provider row from
/// [`provider_colors`] and picks the variant that matches the active scheme.
pub(crate) fn provider_color(provider: &AgentProvider) -> Color {
    let colors = provider_colors(provider);
    match ACTIVE.get().mode {
        PaletteMode::Dark => colors.dark,
        PaletteMode::Light => colors.light,
        PaletteMode::Ansi => colors.ansi,
        PaletteMode::AnsiLight => colors.ansi_light,
    }
}

pub(crate) fn terminal_color() -> Color {
    ACTIVE.get().footer
}

/// Origin glyph: local `·`, remote `↗`.
pub(crate) fn origin_glyph(remote: bool) -> &'static str {
    if remote {
        "↗"
    } else {
        "·"
    }
}

pub(crate) fn origin_style(remote: bool) -> Style {
    let theme = ACTIVE.get();
    Style::default().fg(if remote {
        theme.remote_origin
    } else {
        theme.local_origin
    })
}

pub(crate) fn title_style(active: bool) -> Style {
    let theme = ACTIVE.get();
    if active {
        Style::default()
            .fg(theme.title_active)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.muted_text)
    }
}

pub(crate) fn key_hint_style() -> Style {
    Style::default().fg(ACTIVE.get().key_hint)
}

pub(crate) fn footer_style() -> Style {
    Style::default().fg(ACTIVE.get().footer)
}

/// Help / hint descriptions.
pub(crate) fn help_text() -> Color {
    ACTIVE.get().muted_text
}

/// Error / failed-load markers.
pub(crate) fn failure() -> Color {
    ACTIVE.get().failure
}

/// Inline code and code-block content.
pub(crate) fn code() -> Color {
    ACTIVE.get().code
}

/// Clickable links (underlined).
pub(crate) fn link_style() -> Style {
    Style::default()
        .fg(ACTIVE.get().link)
        .add_modifier(Modifier::UNDERLINED)
}

/// Blockquote content.
pub(crate) fn quote() -> Color {
    ACTIVE.get().quote
}

/// Completed-task and assistant-success markers.
pub(crate) fn success() -> Color {
    ACTIVE.get().success
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_switches_the_active_palette() {
        apply(ThemeMode::Dark);
        let dark_accent = accent();
        apply(ThemeMode::Light);
        assert_ne!(accent(), dark_accent, "light palette must differ from dark");
        apply(ThemeMode::Dark);
        assert_eq!(accent(), dark_accent);
    }

    #[test]
    fn provider_colors_cover_every_agent_with_distinct_schemes() {
        let mut seen_dark = std::collections::HashSet::new();
        for spec in AgentProvider::all() {
            let colors = provider_colors(&spec.provider);
            assert_ne!(
                colors.dark, colors.light,
                "{} must have a light variant distinct from its dark one",
                spec.name
            );
            assert!(
                seen_dark.insert(colors.dark),
                "{} collides with another provider's dark color",
                spec.name
            );
        }
        apply(ThemeMode::Dark);
        let dark = provider_color(&AgentProvider::Hermes);
        apply(ThemeMode::Light);
        assert_ne!(provider_color(&AgentProvider::Hermes), dark);
    }

    #[test]
    fn ansi_provider_colors_emit_no_rgb() {
        for spec in AgentProvider::all() {
            let colors = provider_colors(&spec.provider);
            for color in [colors.ansi, colors.ansi_light] {
                assert!(
                    !matches!(color, Color::Rgb(..)),
                    "{} leaks RGB through the ANSI fallback: {color:?}",
                    spec.name
                );
            }
        }
    }

    #[test]
    fn ansi_light_uses_darker_foregrounds_for_light_backgrounds() {
        let dark = Theme::ansi();
        let light = Theme::ansi_light();
        assert_ne!(light.title_active, dark.title_active);
        // These ANSI colors can wash out against a light default background.
        let assert_dark_foreground = |name: &str, color: Color| {
            assert!(
                !matches!(
                    color,
                    Color::White
                        | Color::Yellow
                        | Color::Green
                        | Color::Cyan
                        | Color::Gray
                        | Color::LightRed
                        | Color::LightGreen
                        | Color::LightYellow
                        | Color::LightBlue
                        | Color::LightMagenta
                        | Color::LightCyan
                ),
                "low-contrast foreground for {name} on a light ANSI background: {color:?}"
            );
        };
        for (name, color) in [
            ("title", light.title_active),
            ("footer", light.footer),
            ("muted text", light.muted_text),
            ("range", light.range_fg),
            ("local origin", light.local_origin),
            ("remote origin", light.remote_origin),
            ("code", light.code),
            ("link", light.link),
            ("quote", light.quote),
            ("success", light.success),
        ] {
            assert_dark_foreground(name, color);
        }
        for spec in AgentProvider::all() {
            assert_dark_foreground(spec.name, provider_colors(&spec.provider).ansi_light);
        }
    }

    #[test]
    fn light_theme_colors_keep_contrast_on_white() {
        // Light-palette label colors render on a white terminal background;
        // each must clear WCAG AA for large text / UI components (3:1).
        // Expose the exact floor here so a new provider cannot silently ship
        // an unreadable light color.
        let contrast = |color: Color| {
            let Color::Rgb(r, g, b) = color else {
                return f64::INFINITY;
            };
            let linear = |channel: u8| {
                let value = channel as f64 / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            let luminance = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
            (1.0 + 0.05) / (luminance + 0.05)
        };
        for spec in AgentProvider::all() {
            let light = provider_colors(&spec.provider).light;
            assert!(
                contrast(light) >= 3.0,
                "{} light color {light:?} has contrast {:.1}:1 on white; darken it",
                spec.name,
                contrast(light)
            );
        }
    }

    #[test]
    fn fixed_preference_disables_auto_polling() {
        assert!(auto_interval().is_some(), "auto mode polls by default");
        apply(ThemeMode::Dark);
        assert_eq!(auto_interval(), None, "fixed dark does not poll");
        apply(ThemeMode::Light);
        assert_eq!(auto_interval(), None, "fixed light does not poll");
        apply(ThemeMode::Auto);
        assert!(auto_interval().is_some());
    }

    #[test]
    fn refresh_outside_auto_mode_never_swaps() {
        apply(ThemeMode::Dark);
        assert!(!refresh_if_changed());
        apply(ThemeMode::Light);
        assert!(!refresh_if_changed());
    }

    #[test]
    fn colorfgbg_treats_paper_whites_as_light() {
        assert_eq!(parse_colorfgbg("0;15"), Some(true), "bright white");
        assert_eq!(parse_colorfgbg("0;7"), Some(true), "white");
        assert_eq!(parse_colorfgbg("0;10"), Some(true), "bright green");
        assert_eq!(parse_colorfgbg("0;11"), Some(true), "bright yellow");
        assert_eq!(parse_colorfgbg("0;14"), Some(true), "bright cyan");
        assert_eq!(parse_colorfgbg("15;0"), Some(false), "black");
        assert_eq!(
            parse_colorfgbg("15;8"),
            Some(false),
            "bright black is a dark background"
        );
        assert_eq!(
            parse_colorfgbg("15;9"),
            Some(false),
            "bright red is a dark background"
        );
        assert_eq!(
            parse_colorfgbg("15;12"),
            Some(false),
            "bright blue is a dark background"
        );
        assert_eq!(
            parse_colorfgbg("15;13"),
            Some(false),
            "bright magenta is a dark background"
        );
        assert_eq!(parse_colorfgbg("15;16"), Some(false), "256-color black");
        assert_eq!(
            parse_colorfgbg("15;232"),
            Some(false),
            "256-color near-black"
        );
        assert_eq!(
            parse_colorfgbg("15;231"),
            Some(true),
            "256-color cube white"
        );
        assert_eq!(parse_colorfgbg("15;default"), None);
        assert_eq!(parse_colorfgbg("garbage"), None);
    }

    #[test]
    fn windows_terminal_dark_backgrounds_are_not_light() {
        // Windows Terminal Campbell / default PowerShell: near-black cell.
        assert!(
            !rgb_is_light(12, 12, 12),
            "WT default background must keep the dark palette"
        );
        // Classic PowerShell conhost blue.
        assert!(!rgb_is_light(1, 36, 86));
        // Light-palette focus_bg (slate-100) — the white bar in #221.
        assert!(
            rgb_is_light(241, 245, 249),
            "light focus veil must classify as light so it is not used on a dark terminal"
        );
    }

    #[test]
    fn colorref_unpacks_win32_bgr() {
        assert_eq!(colorref_rgb(0x000C0C0C), (12, 12, 12));
        assert_eq!(colorref_rgb(0x00562401), (1, 36, 86));
    }
}
