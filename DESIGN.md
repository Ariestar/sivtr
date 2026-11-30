---
name: sivtr
description: A compact admin console for managed terminal and AI session history.
colors:
  ground: "#FAFAFA"
  surface: "#FFFFFF"
  raised: "#F4F4F5"
  rail: "#0A0A0A"
  ink: "#0A0A0A"
  muted: "#737373"
  action: "#0A0A0A"
  healthy: "#3F3F46"
  attention: "#18181B"
  conflict: "#B91C1C"
  rule: "#E5E5E5"
typography:
  display:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "20px"
    fontWeight: 600
    lineHeight: 1.4
    letterSpacing: "-0.025em"
  headline:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "16px"
    fontWeight: 600
    lineHeight: 1.5
  title:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 600
    lineHeight: 1.43
  body:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.33
  label:
    fontFamily: "IBM Plex Mono, ui-monospace, SFMono-Regular, monospace"
    fontSize: "10px"
    fontWeight: 400
    lineHeight: 1.5
    letterSpacing: "0.08em"
rounded:
  sm: "3px"
  md: "5px"
  lg: "8px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "6": "24px"
components:
  button-primary:
    backgroundColor: "{colors.action}"
    textColor: "{colors.surface}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-primary-hover:
    backgroundColor: "rgba(10, 10, 10, 0.9)"
    textColor: "{colors.surface}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-default:
    backgroundColor: "{colors.rail}"
    textColor: "{colors.surface}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-outline:
    backgroundColor: "{colors.surface}"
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
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "0 10px"
    height: "32px"
  state-chip:
    backgroundColor: "transparent"
    textColor: "{colors.muted}"
    rounded: "{rounded.sm}"
    padding: "2px 6px"
  status-cell:
    backgroundColor: "transparent"
    textColor: "{colors.muted}"
    rounded: "{rounded.sm}"
    padding: "2px 6px"
  cloud-stat-cell:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "0px"
    padding: "12px"
  console-row:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "0px"
    padding: "10px 12px"
  inspector-panel:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "0px"
    padding: "0px"
  tab-active:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    rounded: "0px"
    padding: "8px 12px"
  nav-item-active:
    backgroundColor: "rgba(255, 255, 255, 0.1)"
    textColor: "{colors.surface}"
    rounded: "{rounded.md}"
    padding: "0 10px"
    height: "32px"
---

# Design System: sivtr

## Overview

**Creative North Star: "The Continuous Console"**

The web app is one continuous operations surface, not a collection of objects on a page. A black rail, a 48px toolbar, and a full-height split of dense session table and flush inspector share a single grid, a single hairline rule, and a single component vocabulary. Nothing lifts, tilts, or announces itself as an artifact; hierarchy comes from column position, spacing, and a monochrome accent reserved for actions.

Density is the personality. Mono call numbers, counts, generations, and time values sit in fixed columns while Inter carries titles and short prose. Every panel is a white data surface on a neutral ground, divided by hairlines rather than decorative edges. The base layer is deliberately borrowed: shadcn/ui wrappers over Radix for dialogs, tabs, menus, tooltips, and inputs, with TanStack Query for shared state. No hand-rolled base widgets.

Trust is compressed into icons rather than repeated as prose. The rail footer and settings rows are icon-only, with labels and values exposed through tooltips and aria-labels; provenance keeps the explicit `managed / server-decrypted` line. The app makes no zero-knowledge claim.

**Key Characteristics:**
- Neutral ground, white data surfaces, a 208px black rail, and one monochrome action accent.
- A flat table/inspector split where selecting a row updates the inspector in place.
- 44px panel headers, 28–32px controls, hairline dividers, and 3–5px radii.
- IBM Plex Mono for identifiers, counts, time values, and provenance; Inter for reading text.
- Semantic green, amber, and red reserved for healthy, attention, and conflict states.
- Managed-key / server-decrypted trust carried by icons plus tooltips/aria-labels, with explicit text in provenance.

## Colors

The palette is a neutral console ground with one monochrome action accent and one semantic conflict color.

### Primary
- **Console Contrast** (#0A0A0A in light, #FAFAFA in dark): the primary Sync action, focus rings, text caret, active tabs, and the selected-row marker. It is the only action accent; there is no chromatic brand color.

### Secondary
- **Healthy Gray** (#3F3F46): synced and clean states only — state labels and the clean badge.
- **Attention Contrast** (#18181B): missing-session and managed-key attention states only.
- **Conflict Red** (#B91C1C): conflict state and failed actions only. It is the single semantic color, never a decorative accent.

### Neutral
- **Console Ground** (#FAFAFA): page background and scrollbar track. This is the Tailwind `paper` token.
- **Data Surface** (#FFFFFF): table panels, inspector, toolbar, dialogs, menus, and inputs.
- **Raised Surface** (#F4F4F5): row hover, selection wash, and code strips. This is the Tailwind `surface` token.
- **Black Rail** (#0A0A0A): the navigation rail, dialog scrim at 40%, and text selection.
- **Ink** (#0A0A0A): titles, body text, and values on light surfaces.
- **Muted Gray** (#737373): column heads, field labels, secondary metadata, and inactive text.
- **Rule Gray** (#E5E5E5): all hairline borders, cell dividers, and quiet input strokes.

**The Signal Budget Rule.** Contrast is action and selection; red carries conflict only. Semantic color never decorates a neutral surface.

**The Declared Trust Rule.** Carry the managed-key / server-decrypted boundary in rail-footer and settings icons with tooltip/aria labels, and state `managed / server-decrypted` explicitly in provenance; never imply zero-knowledge or unbreakable privacy.

## Dark Mode

The console ships light, dark, and system themes through `next-themes` (`class` strategy). Dark is the default; theme choice is user-controlled from the toolbar and persisted in local storage, and system mode honors `prefers-color-scheme`. All colors resolve through CSS tokens so no component maintains a second dark palette.

### Dark Tokens

- **Ground:** `#000000`
- **Surface:** `#000000`
- **Raised Surface:** `#0A0A0A`
- **Rail:** `#000000`
- **Ink:** `#FAFAFA`
- **Muted:** `#8A8A8A`
- **Accent:** `#FAFAFA`
- **Accent Ink:** `#000000`
- **Rule:** `#262626`
- **Healthy Gray:** `#D4D4D4`
- **Attention Contrast:** `#FAFAFA`
- **Conflict Red:** `#F87171`

**The Pure Black Rule.** Dark mode uses true black for both the page and data surfaces; structure comes from hairlines and raised washes, never from tinted panels.

**The One Token Rule.** Components use the same semantic classes in both themes; only the CSS custom properties change. Do not add component-specific theme overrides.

**The No-Flash Rule.** Theme state is owned by `next-themes`; script materialization runs before paint and no page-level loading shell may change width or color during hydration.

## Typography

**Display Font:** Inter (with ui-sans-serif, system-ui, sans-serif fallbacks)
**Body Font:** Inter (same fallback stack)
**Label/Mono Font:** IBM Plex Mono (with ui-monospace, SFMono-Regular, monospace fallbacks)

Both families are self-hosted through `@fontsource` imports in `web/app/layout.tsx`. The pairing is a workhorse UI sans plus a precise data mono: Inter stays quiet and direct, while IBM Plex Mono makes identifiers and measurements feel authoritative rather than decorative. No type in the app exceeds 20px.

### Hierarchy
- **Display** (600, 20px, 1.4, -0.025em): session detail title; the largest type in the app.
- **Headline** (600, 16px, 1.5): dialog titles and error-state headings.
- **Title** (600, 14px, 1.43): page header and panel/section headers.
- **Body** (400–500, 12px, 1.33): session titles, navigation, buttons, turn text, and descriptions; 11px for compact cells and controls.
- **Label** (400, 10px, 0.08em tracking, uppercase for field names and column heads): call numbers, counts, time values, generations, source, state codes, and provenance values; runs tabular.

**The Tabular Data Rule.** Identifiers, counts, generations, durations, time values, and provenance values use IBM Plex Mono with tabular numerals; Inter owns everything meant to be read as prose.

## Layout

At md and wider the shell is a `208px 1fr` grid: a full-height black rail beside a content column. The sticky toolbar is 48px tall (`h-12`) with a rule-gray bottom border; panel headers are 44px (`h-11`); the below-md horizontal nav is 36px (`h-9`) and puts Sync first. Main content is capped at 1500px with 16px side padding, rising to 24px at md+.

The first viewport is a flat split at lg: a session table at `minmax(0,1.25fr)` and an inspector at `minmax(360px,.75fr)`, separated by one rule-gray border. Table columns use fixed tracks — call number 104px, session `minmax(0,1fr)`, provider 90px, records 64px, state 88px — with a 12px gap. Below lg the inspector stacks under the table and the numeric columns collapse into a compact mono subtitle; the mobile nav scrolls horizontally with Sync leading.

Rhythm is 4px micro spacing, 8px cell padding, 12px column gaps, 16px panel padding, and 24px page gutters. Controls sit in a compact band: small inputs and buttons are 28px (`h-7`), default buttons and fields are 32px (`h-8`), and section headers are 44px.

**The Persistent Grid Rule.** Selecting a row updates the inspector in place inside the same grid; opening evidence never pushes a lifted object or changes the surrounding layout.

## Elevation & Depth

Surfaces are flat at rest. Depth exists only for transient overlays: dialogs, dropdown menus, and tooltips use one ambient token. The selected row's 2px contrast inset marker is an inset accent, not a lift. Rows, panels, and the inspector carry no shadow.

### Shadow Vocabulary
- **Overlay** (`box-shadow: 0 8px 24px rgba(15, 23, 42, 0.12)`): the single ambient lift for dialogs, dropdowns, and tooltips.
- **Selection marker** (`box-shadow: inset 2px 0 0 0 #0A0A0A`): a flat 2px contrast accent at the left edge of the selected row.

**The Ambient-Only Rule.** Static surfaces stay shadowless; the overlay token belongs to transient layers only.

## Shapes

Corners are small and functional: 3px on chips, badges, and the rail monogram; 5px on buttons, inputs, selects, nav items, and menus; 8px on the transient dialog only. One-pixel rule-gray borders and dividers do the structural work. Rows and panels are square-edged and flush inside their grid; no surface is tilted, dressed with corner marks, or given a card-like lift.

## Components

### Buttons
- **Shape:** 5px radius; 32px default height, 28px small variant, 32px square icon variant.
- **Primary:** contrast fill (`accent`) with inverse text (`accent-ink`), 12px horizontal padding — Sync and confirmations. Hover drops to 90% opacity.
- **Default:** same contrast fill. **Outline:** surface fill, rule border, ink text, raised-surface hover. **Ghost:** transparent with ink text and a raised-surface hover wash.
- **Focus / Disabled:** 2px accent ring with 1px paper offset; 50% opacity and no pointer events when disabled.

### Inputs & Fields
- **Style:** 32px height, 5px radius, rule-gray border, surface fill, 10px horizontal padding, 12px ink text; compact fields use 28px and 11px text. Caret is accent.
- **Focus:** 2px accent ring with a 1px paper offset. Disabled fields are not-allowed at 50% opacity. Selects match the same geometry.

### State Chips & Status Cells
- **Style:** 3px radius, 1px border, 10px uppercase mono with 0.08em tracking and 6px/2px padding; square-cornered and flat.
- **State:** synced uses healthy green, conflict uses conflict red, remote-only and local use muted slate with a rule border. Labels shorten below sm.
- **Icon + value:** each cell pairs a 12px Lucide state icon with a mono state code (`SYNC`, `CNFL`, `RMTE`, `LOC`; `S/C/R/L` below sm); the full state is exposed through `aria-label`/tooltip rather than visible prose.

### Cloud Stat Cells
- **Style:** square white cell with 12px padding and hairline dividers; a 14–16px Lucide icon sits over a 12px mono tabular value.
- **Label:** the label lives in the tooltip and the `aria-label` reads `label: value`; visible prose is limited to the value itself.

### Console Rows
- **Shape:** flat, square-edged, bottom-bordered with rule gray at 70% opacity; 10px/12px cell padding.
- **Content:** mono call number, title, provider, tabular record count, and state chip in fixed tracks at lg; stacked with a mono subtitle below lg.
- **State:** hover and selection use a raised-surface wash; the selected row adds the 2px contrast inset marker. Focus-visible suppresses the default outline in favor of the wash.

### Inspector Pane
- **Style:** flush white panel sharing the table's border; 44px header with title over a mono call number/revision line, then a three-cell metadata strip divided by hairlines.
- **Content:** tabs for Turns, Provenance, and Sharing; provenance always includes the managed-key / server-decrypted line; footer holds Open session and the capability shortcut.

### Tabs
- **Style:** Radix trigger strip with a rule-gray bottom border; 11px medium text, 12px horizontal padding, and vertical rules between triggers.
- **State:** active trigger gets a 2px accent bottom border and ink text; inactive is muted; focus uses the accent ring.

### Navigation
- **Style:** black rail with white text at 65%, 32px items, 5px radius, 12px labels, and Lucide 14px icons. Below md the labels become compact chips in the sticky horizontal nav; active chips use ink on paper.
- **State:** active rail item is a 10% white wash with full white text; hover raises inactive items to a 5% white wash.

### Trust Indicators
- **Rail footer:** icon-only KeyRound, Database, and GitBranch buttons at 14px; white/45 idle, white/5 hover, and right-side tooltips with aria-labels carry the labels and generation value.
- **Settings rows:** icon plus mono value only; `managed` and `server` appear without inline Key/Decrypt prose because the label is supplied by tooltip and aria-label.
- **Provenance:** the only visible prose statement of the trust boundary remains `managed / server-decrypted`.

**The Borrowed Primitive Rule.** Use shadcn/ui wrappers over Radix for base behavior and TanStack Query for shared state; do not hand-roll base UI primitives or costume controls.

## Do's and Don'ts

### Do:
- **Do** keep the 208px rail at md+ and replace it with the horizontal nav below md.
- **Do** keep the 48px toolbar, 44px panel headers, and 28–32px controls.
- **Do** mark the selected row with a 2px contrast inset marker and a raised-surface wash.
- **Do** carry trust through rail-footer and settings icons with tooltip/aria labels, and state `managed / server-decrypted` explicitly in provenance.
- **Do** pair status and Cloud stat cells with an icon and a mono value; expose labels through tooltips/aria-labels.

### Don't:
- **Don't** add publish, share-web, group, backup, or old sync surfaces.
- **Don't** imply zero-knowledge or unbreakable privacy in copy or badges.
- **Don't** spell out rail-footer or settings labels inline where the icon and tooltip already carry them.
- **Don't** tilt, rotate, or lift surfaces with card-like depth or decorative marks.
- **Don't** color non-state UI with the semantic green, amber, or red.
- **Don't** replace Radix/TanStack primitives with bespoke controls.

**The No Legacy Surface Rule.** Publish, share-web, group, backup, and old sync surfaces are removed; this console is the single management surface.
