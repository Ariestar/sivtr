---
name: sivtr
description: An attention-first native ADE for parallel agents, terminals and human decisions.
colors:
  ground: "#FFFFFF"
  card: "#FFFFFF"
  surface: "#F5F5F3"
  sidebar: "#F3F3F1"
  sidebar-accent: "#E8E8E5"
  selection: "#11111114"
  popover: "#FFFFFF"
  ink: "#111111"
  muted: "#6E6E6A"
  rule: "#E2E2DF"
  accent: "#111111"
  accent-ink: "#FFFFFF"
  verified: "#2F6B4F"
  warn: "#9A6700"
  danger: "#B42318"
typography:
  display:
    fontFamily: "system-ui, sans-serif"
    fontSize: "17px"
    fontWeight: 600
    lineHeight: 1.4
    letterSpacing: "-0.01em"
  headline:
    fontFamily: "system-ui, sans-serif"
    fontSize: "16px"
    fontWeight: 600
    lineHeight: 1.5
  title:
    fontFamily: "system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 600
    lineHeight: 1.4
  body:
    fontFamily: "system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 500
    lineHeight: 1.4
  data:
    fontFamily: "IBM Plex Mono, ui-monospace, SFMono-Regular, monospace"
    fontSize: "11px"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  sm: "4px"
  md: "6px"
  lg: "10px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "6": "24px"
components:
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.accent-ink}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-primary-hover:
    backgroundColor: "rgba(17, 17, 17, 0.9)"
    textColor: "{colors.accent-ink}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-outline:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "0 10px"
    height: "28px"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  input-field:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "0 10px"
    height: "32px"
  state-chip:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.muted}"
    rounded: "999px"
    padding: "2px 8px"
  console-row:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "0px"
    padding: "10px 16px"
  sidebar-item-selected:
    backgroundColor: "{colors.selection}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "0 8px"
    height: "30px"
  section:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "0px"
    padding: "0px"
  dialog:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "{rounded.lg}"
    padding: "20px"
---

# Design System: sivtr

## Overview

**Creative North Star: "One foreground, quiet periphery"**

The console is an attention-first native ADE, not a history management dashboard or a chat front end. It uses the system UI font for chrome, labels, and prose, and reserves IBM Plex Mono for data only: identifiers, paths, counts, generations, sizes, timestamps, and provenance. The persistent shell is Navigator (left work switcher) + Surface (center Conversation mainline) + one Live graph (right peripheral topology of agents, subagents, terminals and tool calls), with Peek as a side view and explicit promotion to a temporary centered focus with a Back-to-Conversation bar. Terminal and Changes are objects reached through the graph/side summary, never a parallel tab strip competing with Conversation. Focus/Zen hides the periphery; it is an aid, not a prerequisite for calm behavior. Version history, fork/merge/split and protocol configuration are advanced actions behind More/History or settings, never the default visual hierarchy.

Hierarchy comes from position, spacing, typographic weight, surface washes (`bg-surface`, `bg-selection`), and a single monochrome accent. System application menus, the command palette, keyboard shortcuts, native dialogs, popovers, context menus, selects, and inputs carry interaction. One chip vocabulary defines badges, normal-case labels, and status stamps. The base layer is Native Shell (NSH): `nsh` views and signals with `nsh/base` controls, wrapped by the shared primitives in `desktop/src/ui/*` and styled through the semantic tokens in `desktop/theme.json`. Public hosted share pages remain a separate server-rendered Cloudflare Worker in `deploy/cloudflare-share` and are not part of the desktop shell.

Trust is stated plainly and carried through native menus and settings: the session Provenance section keeps the explicit `managed / server-decrypted` line, Settings states that S3 credentials live in the OS keychain and secrets are never returned to the console, and Cloud describes the remote and cipher without marketing claims. The app makes no zero-knowledge claim.

**Key Characteristics:**
- Native desktop layout: resizable Navigator sidebar, three-region Attention Shell (Navigator / Conversation Surface / collapsible Live graph), bottom navigation on narrow windows; secondary management screens stay flat and quiet.
- System UI typography (`system-ui, sans-serif`) for chrome, labels, headings, prose, and buttons; IBM Plex Mono only for data and code.
- Normal-case labels and section headings throughout; no uppercase mono label walls.
- Flat sections separated by hairline rules and surface washes; card walls are removed from Shares, Cloud, and Settings, and `Panel` primitives remain available for dense Studio work surfaces.
- One monochrome accent, a selection wash (`bg-selection`), and semantic colors for verified, warning, and danger states only.
- Native application menus, command palette, shortcuts, dialogs, popovers, context menus, selects, text inputs, and checkbox rows.
- OS light/dark appearance through `appearance: "system"`, with all colors resolved through `desktop/theme.json`.
- Managed-key / server-decrypted trust wording retained in provenance and Settings; never imply zero-knowledge.

## Stack and Component Map

- **Entry:** `desktop/App.tsx` mounts the NSH window (`Window id="main"`, title `sivtr`) with `desktop/src/app/shell.tsx` inside; it registers the bundled IBM Plex Mono WOFF2 faces and installs the in-process Thread API transport from `desktop/src/api/index.ts`.
- **Tokens and shell config:** `desktop/theme.json` holds the light/dark semantic colors, radii, and font variables (`font-sans: system-ui, sans-serif`, `font-mono: IBM Plex Mono, ...`). `desktop/nsh.json` names the Tailwind font families, overlay shadow, `appearance: "system"`, and window sizing (`1200x720` default, `360x600` minimum). Components never carry a second palette.
- **Shell and app services:** `desktop/src/app/shell.tsx` renders the resizable sidebar, footer navigation, route frames, mobile bottom nav, toast host, and command palette, and binds the native application menu (`commands.ts`) and shortcuts. `router.ts` is the signal router; `toolbar.tsx` is the shared `RouteToolbar` / `SidebarToggle`; `sync-status.tsx` is the toolbar sync chip and popover; `cloud-state.ts`, `shell-state.ts`, and `library-state.ts` hold shared state; `command-palette.tsx` is the native command palette.
- **Primitives:** `desktop/src/ui/*` (`Panel`, `Button`/`IconButton`/`GlyphButton`, `Icon`, `TextInput`, `Select`, `Badge`, `StatusStamp`, `Tabs`/`Segmented`, `Modal`/`ConfirmDialog`, `EmptyState`/`ErrorState`/`Skeleton`, `ToastHost`, `PageScroll`/`ScrollArea`, `SessionRow`) wrap `nsh` and `nsh/base` controls with the vocabulary below.
- **Screens:** `desktop/src/screens/work-sidebar.tsx` (persistent Navigator), `work-home.tsx` (focused work chooser), `thread-detail.tsx` (Thread Surface + Radar), `room-activity.tsx` (Radar/Peek and Activity/Terminal surfaces), `room-composer.tsx` (prompt-first composer with hidden execution settings), `room-changes.tsx` (rail summary and central Changes Surface), `threads.tsx` (secondary Thread history/replica), `attention.tsx` (Inbox/Tasks), `terminal-history.tsx`, `settings.tsx`.
- **Console models and controls:** `desktop/src/console/*` holds pure presentation models and tests for Library, Session, Shares, Cloud, and Settings (`shares-model.ts`, `cloud-model.ts`, `settings-model.ts`, `library-model.ts`, `session-model.ts`), plus shared control wrappers (`controls.tsx`: `tooltipBubble`, `MaskedInput`, `CheckRow`, `FieldRow`, `DetailRow`, `SectionTitle`) and clipboard helpers.
- **Studio:** `desktop/src/studio/*` holds the workbench, reader, inspector, diff view, attachments, branch board, share panel, and cloud panels over the ported domain modules in `desktop/src/lib/*`.
- **Backend bridge:** `desktop/ext/sivtr-native` is the Rust `nshm` extension that talks to the local daemon (protocol 10); the Thread endpoint in `desktop/src/api/*` preserves validation and allowlists in-process.
- **Public share pages:** `deploy/cloudflare-share` is the separate Cloudflare Worker hosting read-only public links; it carries its own HTML conversation renderer and share token stylesheet.

## Colors

The palette is a neutral desktop ground with one monochrome accent and three semantic state colors.

### Primary
- **Ink / Accent** (`#111111` light, `#F2F2F0` dark): primary actions, focus rings, text caret, active tabs, selected text, and monochrome identity. `accent-ink` is the inverse text (`#FFFFFF` light, `#161615` dark). There is no chromatic brand color.

### Semantic States
- **Verified** (`#2F6B4F` light, `#7BB89B` dark): synced, connected, and active states only.
- **Warning** (`#9A6700` light, `#E0A84A` dark): pending, expiring, and attention states only.
- **Danger** (`#B42318` light, `#F28B82` dark): conflicts, failed actions, missing shares, and destructive confirmations only. It is never a decorative accent.

### Neutral
- **Ground** (`#FFFFFF` light, `#161615` dark): page background (`background`).
- **Card** (`#FFFFFF` light, `#1C1C1B` dark): editor surfaces, dialogs, inputs, and controls that sit above the ground.
- **Surface** (`#F5F5F3` light, `#242422` dark): quiet washes, hover, count strips, code blocks, and secondary controls.
- **Sidebar** (`#F3F3F1` light, `#1B1B1A` dark) and **Sidebar Accent** (`#E8E8E5` light, `#2A2A28` dark): navigation background and hover wash.
- **Selection** (`#11111114` light, `#FFFFFF1C` dark): selected rows, sidebar items, and active menu/list selection.
- **Popover** (`#FFFFFF` light, `#232321` dark): floating menus, popovers, and tooltips.
- **Ink** (`#111111` light, `#F2F2F0` dark): titles, body text, and values.
- **Muted** (`#6E6E6A` light, `#A1A19C` dark): secondary metadata, helper text, and inactive icons.
- **Rule** (`#E2E2DF` light, `#302F2C`/`#33332F` dark): hairlines, dividers, and quiet control strokes. **Border** is `#E2E2DF` light / `#33332F` dark.

**The Signal Budget Rule.** Contrast is action, data, and selection; semantic color carries state or conflict only. Semantic color never decorates a neutral surface.

**The Declared Trust Rule.** State `managed / server-decrypted` explicitly in provenance, state that S3 secrets are stored in the OS keychain and never returned to the console, and never imply zero-knowledge or unbreakable privacy.

## Appearance and Dark Mode

The console follows the OS appearance (`appearance: "system"` in `desktop/nsh.json`) and also offers System / Light / Dark through the native View → Appearance menu and the command palette (`setColorScheme` in `desktop/src/app/shell-state.ts`). `desktop/theme.json` owns both palettes; all colors resolve through the shared semantic tokens so no component maintains a second dark palette.

### Dark Tokens

- **Ground:** `#161615`
- **Card:** `#1C1C1B`
- **Surface:** `#242422`
- **Sidebar:** `#1B1B1A`
- **Sidebar Accent:** `#2A2A28`
- **Selection:** `#FFFFFF1C`
- **Popover:** `#232321`
- **Ink:** `#F2F2F0`
- **Accent:** `#F2F2F0` / **Accent Ink:** `#161615`
- **Muted:** `#A1A19C`
- **Rule / Border:** `#302F2C` / `#33332F`
- **Verified:** `#7BB89B`
- **Warning:** `#E0A84A`
- **Danger:** `#F28B82`

**The Warm Neutral Rule.** Dark mode uses a warm neutral ground and layered surfaces rather than pure black or tinted panels; structure comes from hairlines and surface washes.

**The One Token Rule.** Components use the same semantic classes in both themes; only token values in `desktop/theme.json` change. Do not add component-specific theme overrides.

**The No-Flash Rule.** Theme state is resolved by NSH before the first frame (`appearance` + `theme.json`); no loading shell may change width or color during startup.

## Typography

**UI Font:** `system-ui, sans-serif` for chrome, labels, headings, prose, buttons, and form text.
**Data/Mono Font:** IBM Plex Mono (`IBM Plex Mono, ui-monospace, SFMono-Regular, monospace`) for identifiers, paths, counts, generations, sizes, timestamps, provenance values, and code.

The IBM Plex Mono WOFF2 faces are self-hosted in `desktop/assets/fonts/` and registered in `desktop/App.tsx`; the system UI font needs no download. `desktop/nsh.json` names both families for the native Tailwind theme. System text stays quiet and native; IBM Plex Mono makes data authoritative rather than decorative.

### Hierarchy
- **Display** (600, 17px, 1.4): session detail titles; hero metrics are capped at 15–16px mono data, not oversized headline numbers.
- **Headline** (600, 16px, 1.5): dialog titles.
- **Title** (600, 13px, 1.4): screen headers, panel/section headers, row titles, list titles.
- **Body** (400–500, 12–13px, 1.4–1.5): navigation, buttons, session prose, descriptions, field labels, and settings help; conversation prose reads at 14px/1.6.
- **Label** (500, 11–12px, normal case): table heads, badges, chips, and quiet metadata labels use the system UI font in normal case, never uppercase mono tracking.
- **Data** (400, IBM Plex Mono, tabular numerals, 11px): call numbers, counts, generations, time values, sizes, durations, tokens, paths, and provenance values.

**The Data-Only Mono Rule.** IBM Plex Mono is reserved for data and code. Chrome, labels, headings, buttons, badges, and prose use the system UI font. Labels are normal case.

**The Readability Rule.** Nothing is set below 10px; 10px is limited to compact Studio micro-labels where `PanelLabel` remains, and anything read as a value or sentence is 11px or larger. Section descriptions and help text use 12px with comfortable line height.

## Layout

At `windowSize().width >= 900` the shell is a resizable **Navigator** (`sidebarWidth` default `224px`, range `200–360px`, toggle with `mod+b` or `SidebarToggle`) beside the **Surface**. The Surface owns a foreground Thread and a collapsible **Radar** (`290px` at desktop widths; the rail can be hidden without hiding the work). Below 900px the Navigator becomes a compact bottom navigation bar and Radar can take the full Surface when opened. Navigator is the primary work switcher: Needs you at the top, stable project/workspace groups, and a quiet collapsed Working summary plus secondary History/Terminal/Tasks/Replica/Settings links.

The Thread owns a minimal header: title, project/context, working badge, Return/Focus/Live graph toggles and `More`. There is **no** persistent Conversation/Terminal/Changes tab strip. The center is the Conversation mainline; promoting a Peek node (Activity, Terminal, Changes) or the expanded Live graph replaces the center temporarily with a Back-to-Conversation bar. Clicking a Live graph node opens side Peek; `Open in Surface` promotes it. Native menus, command palette (`mod+k`), search (`mod+f`), Return to focus (`mod+shift+backspace`), and appearance commands remain available. Lists use flat hairline rows and selection washes rather than nested cards; Settings caps at `1120px`.
- **Session / Reader:** route toolbar with Back, sidebar toggle, and `SyncStatus`; header with wrapping session title, id line, `StatusStamp`, and primary Open Studio action; Conversation / Details tabs. Conversation renders prose messages and code blocks within a readable width. Details is an inspector-style column with Facts, Provenance (`managed / server-decrypted` plus session/source/revision/lineage), Sharing (scoped read-only links, Create share, Revoke/Detach), and Local storage (Remove local copy behind a `ConfirmDialog`).
- **Studio:** opened from a session or Session menu; the workbench, reader, inspector, attachments, branches, share, cloud panels, and version tools live under `desktop/src/studio/*`.
- **Shares:** flat list page: header with title, share count, and scope copy; a subtle surface count strip (active, expiring, expired, outgoing, incoming, shared bytes); a clean table with normal-case column heads (ID, Scope, Recipient, Mode, Status, Expires, action); semantic status badges; and compact stacked rows below `md`. Revoke/Detach remains an icon action with tooltip, label, and confirmation-free direct revoke; peer shares stay read-only and defer to `sivtr share grants`. Loading uses skeleton rows; error and empty states reuse `EmptyState`.
- **Cloud:** flat sync center: status header (title Cloud library, normal-case status badge, one-line description, primary Sync now when connected); error alert strip with Retry; loading skeleton sections; disconnected instructive state with `sivtr sync init --remote file:///path/to/sivtr-cloud`, Copy command, and Retry; connected summary (Remote library vs This device with session counts, generation, coverage bar); then Queue (changed/missing/cloud-only stats and issue rows linking to sessions, or "No pending changes") beside Connection (Remote with copy, Generation, Device, Created, Cipher AES-256-GCM, Coverage, Content, Chunks). Flat sections separated by hairlines, no card walls or icon circles.
- **Settings:** native preferences: `200px` category navigation (Cloud, Object storage, Credentials, Capture, Editor & hotkey, MCP & embedding, Local archive) with a surface wash and selection state beside flat content sections separated by hairlines (`max-width: 1120px`). A sticky save bar carries the config status and Save settings (plus Retry when configuration cannot load). Section headings are normal-case system text with a quiet icon; form rows pair a label/help column with native `TextInput`, `MaskedInput`, `Select`, and `CheckRow` controls; descriptions are 12px muted prose. All sections keep their fields and mutations: Cloud sync/open, S3 object storage details, OS-keychain credentials (clear masked fields after save; Remove), Capture & sync (pty proxy, max age), Editor & hotkey (editor, hotkey, TUI theme), MCP & embedding (idle, endpoint, model, key env, batch), Local archive (archive/home/size/records/workspaces/reclaimable, Vacuum/Prune with `ConfirmDialog`, offloaded sessions with Restore and error Retry). Narrow windows stack the category nav above the content and keep the save bar sticky.

**The Persistent Grid Rule.** Selecting a session updates the reader in place inside the same Library workspace; filters update the list in place without changing the surrounding layout.

## Elevation & Depth

Surfaces are flat at rest. Depth exists only for transient overlays: dialogs, popovers, menus, and tooltips use one overlay shadow (`shadow-overlay`: `0 8px 24px rgba(0, 0, 0, 0.24)`). Selected rows and sidebar items use the `bg-selection` wash, not a shadow. Static sections, rows, and toolbars carry no shadow.

**The Ambient-Only Rule.** Static surfaces stay shadowless; the overlay token belongs to transient layers only.

## Shapes

Corners are functional: `4px` on small controls and checkboxes, `6px` on buttons, inputs, selects, sidebar items, menu items, and list rows, `10px` on transient dialogs and popovers, and full pills (`rounded-full`) on badges and filter chips. Selects and inputs follow the shared native wrappers. One-pixel `border-rule` hairlines do the structural work; no gradients, dashed connectors, corner marks, or decorative circles.

## Components

### Sections and Panels
- **Flat sections:** Shares, Cloud, and Settings use sections separated by `border-b border-rule` (or `border-t`) and occasional `bg-surface/50` strips; no nested bordered cards. Section headers are a 14px muted icon plus a 13px semibold normal-case title.
- **Panels:** `Panel` (`border border-rule bg-card`, no shadow), `PanelHeader` (44px, 14px muted icon, 13px semibold title, 11px meta, right actions), `PanelBody`, and `PanelLabel` remain in `desktop/src/ui/panel.tsx` for dense Studio work surfaces; do not reintroduce card walls on Shares, Cloud, or Settings.

### Buttons
- **Shape:** `6px` radius; 32px default height, 28px small, 32px square icon.
- **Primary:** contrast fill (`bg-accent text-accent-ink`), one main action per area (Open Studio, Sync now, Save settings, Create/Create share). Hover is 90% accent.
- **Outline:** card fill, rule border, ink text, surface hover. Destructive outline actions use danger border/text and a `ConfirmDialog`. **Ghost:** transparent with surface hover, used for toolbar/row icon actions.
- **Focus / Disabled:** visible focus ring (`focus-visible:ring-2 ring-ring`); disabled at 50% opacity. Icon-only buttons carry an `accessibilityLabel` and tooltip.

### Inputs & Fields
- **Style:** 32px height, `6px` radius, rule border, card fill, 10px horizontal padding, 13px ink text; `TextInput` and `MaskedInput` share the same native styling and caret accent. Focus uses `border-accent`.
- **Selects:** all selects go through the shared `Select` wrapper (native popup, chevron, same geometry) — no ad hoc select classes.
- **Checkboxes:** `CheckRow` exposes `role="checkbox"` with checked state; the 16px box fills with the accent and an inverse check. Labels are normal-case 13px ink text.

### Badges & Status Stamps
- **Badges:** rounded pills, `text-[11px] font-medium` normal-case, 1px border, 12px icon; default is `bg-surface text-muted`, verified uses the verified token, warning uses warn, danger uses danger. Semantic badges mark status and issue kind.
- **StatusStamp:** synced/pending/local/unknown/checking state shown as icon + short label; full description exposed through tooltip and accessibility label.

### Lists & Tables
- **Library list:** `SessionRow` rows with selection wash, title and metadata stack, cloud state stamp, and updated time; no table card wrapper.
- **Shares table:** flat rows matching the Library type scale with normal-case column heads; below `md` each row collapses to an ID row with badge/meta and the row action.
- **Queue/issue rows and detail rows:** hairline-separated rows (`border-rule/70`, last row borderless) with muted 12px labels and 11px mono values; interactive linked rows keep an accessible link role and navigation.

### Empty States & Dialogs
- **EmptyState / ErrorState:** quiet icon tile, 13px medium title, 13px muted description, optional action (Browse library, Retry, Clear filters).
- **ConfirmDialog / Modal:** native NSH Dialog with title, description, Cancel, and confirm action; destructive confirmations use the danger outline treatment. `window.confirm` is not used in shared screens.

### Conversation (Thread mainline)
- `desktop/src/screens/thread-detail.tsx` renders a T3-informed transcript: user prompts are quiet right-aligned rounded bubbles (`bg-surface`, max 86% width); assistant replies are plain left-aligned prose with a muted author line; system/reasoning rows use a subtle rule inset. Turn metadata (number, provider/source, time, short hash, selection box) stays small and muted above the messages rather than making every Turn a bordered card.
- Tool activity is a single muted disclosure line summarized in T3-style counts (`Ran 2 commands · Edited 1 file · 1 failed`) with a Details toggle; raw action inputs/outputs never enter the mainline until expanded. Streaming live turns show a compact `Working` row with Stop and Markdown reply instead of a boxed status card. The composer is a rounded prompt-first card; execution settings stay hidden, and Connect agent fills a real ACP profile.
- Public hosted share pages remain the separate server-rendered Cloudflare Worker with its own light/dark tokens and are not styled by the desktop app.

### Navigation & Menus
- **Sidebar:** `bg-sidebar` with `border-sidebar-border`; 30px items, `6px` radius, 15px Lucide icons, 13px normal-case labels; selected item uses `bg-selection` and medium ink text; hover uses `bg-sidebar-accent`. Sections (Library states, Workspaces, Providers) are collapsible; footer items show Shares, Cloud, and Settings with the cloud status label.
- **Narrow navigation:** 48px bottom bar with four labeled tabs (Library, Shares, Cloud, Settings), selected tab washed with `bg-selection`.
- **Native menus and shortcuts:** application menu built in `desktop/src/app/commands.ts`, command palette over `nsh/base` `Command` in a native Dialog, and keymap-bound shortcuts (`mod+k`, `mod+f`, `mod+b`, `mod+,`, `mod+1/2/3`, `mod+e`, `mod+shift+s`).
- **Overlays:** `Select`, `Popover`, `ContextMenu`, `Tooltip`, and `Dialog` all come from `nsh/base` and share the overlay shadow and `border-rule bg-popover` surface.

### Trust Indicators
- **Settings:** the Cloud/Object storage/Credentials sections show the remote, OS-keychain credential source, and state that secrets are never returned to the console and are stored in the OS keychain.
- **Provenance:** the visible prose statement of the trust boundary remains `managed / server-decrypted`.
- **Cloud:** shows the configured remote, device id, generation, and cipher (AES-256-GCM) without implying zero-knowledge.

**The Native Primitive Rule.** Use NSH views (`nsh`) and `nsh/base` controls through the shared `desktop/src/ui/*` and `desktop/src/console/controls.tsx` wrappers, and signals/resources for state; do not hand-roll base UI primitives or costume controls.

## Do's and Don'ts

### Do:
- **Do** use the system UI font for chrome, labels, prose, buttons, and headings; reserve IBM Plex Mono for data and code.
- **Do** keep the resizable sidebar at `>= 900px` and the four-tab bottom navigation below 900px.
- **Do** keep the 48px per-screen toolbar, 6px control radii, and 12–16px section rhythm.
- **Do** build Shares, Cloud, and Settings from flat hairline-separated sections and surface washes; use `Panel` only for dense Studio work surfaces.
- **Do** use normal-case labels and semantic badges with the verified/warning/danger tokens for state.
- **Do** use the shared `Button`, `IconButton`, `TextInput`, `MaskedInput`, `Select`, `CheckRow`, `Badge`, `StatusStamp`, and `ConfirmDialog` wrappers.
- **Do** keep native menus, the command palette, and `SyncStatus` popover aligned with screen actions.
- **Do** state `managed / server-decrypted` in provenance and keep Settings credential copy explicit.

### Don't:
- **Don't** add publish, share-web, group, backup, or old sync surfaces.
- **Don't** imply zero-knowledge or unbreakable privacy in copy or badges.
- **Don't** reintroduce card walls, nested bordered cards, or boxed admin panels on Shares, Cloud, or Settings.
- **Don't** use uppercase mono labels for section headings, table heads, or badges.
- **Don't** use IBM Plex Mono for chrome, labels, buttons, or prose.
- **Don't** use giant rounded icon circles, dashed connector lines, gradients, or oversized hero numbers.
- **Don't** color non-state UI with semantic red; reserve danger for conflict, failure, and destructive confirmations.
- **Don't** replace NSH primitives or `desktop/src/ui/*` wrappers with bespoke controls.

**The No Legacy Surface Rule.** Publish, share-web, group, backup, and old sync surfaces are removed; this console is the single management surface.
