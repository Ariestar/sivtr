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
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.5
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
  console-row:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "0px"
    padding: "10px 16px"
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

The desktop console is one continuous operations surface, not a collection of floating objects. A black rail, a 48px toolbar, square flat panels, and one shared grid carry every page: Overview, Library, Studio, Shares, Cloud, and Settings. Nothing lifts, tilts, or announces itself as an artifact; hierarchy comes from column position, spacing, typographic scale, and a monochrome accent reserved for actions.

Density is the personality, but density is structured. Mono call numbers, counts, generations, and time values sit in fixed columns while Inter carries titles and short prose. One panel primitive (`Panel` / `PanelHeader` / `PanelBody`) defines every data surface: `border border-rule bg-card`, no shadow, 44px headers, and hairline-divided sections instead of nested bordered cards. One chip vocabulary defines badges and status stamps. The base layer is Native Shell (NSH): `nsh` views and signals with `nsh/base` controls, wrapped by the shared console primitives in `desktop/src/ui/*` and styled through the semantic classes and tokens in `desktop/theme.json`. Public hosted share pages remain a separate server-rendered Cloudflare Worker in `deploy/cloudflare-share` and are not part of the desktop shell.

Trust is compressed into icons in the rail footer and settings rows, with labels and values exposed through tooltips and accessibility labels; the session detail Provenance section keeps the explicit `managed / server-decrypted` line, and Settings states that secrets are never returned to the console. The app makes no zero-knowledge claim.

**Key Characteristics:**
- Neutral ground, white data surfaces, a 208px black rail, and one monochrome action accent.
- Flat panels with 44px headers, hairline row dividers, 16px page rhythm, and 3–5px radii; no nested bordered cards.
- A readable type scale: 13px row titles, 12–13px Inter prose, 11px Plex Mono metadata, 14px section/panel titles, 16–20px display values, 10px uppercase mono only for table heads, chips, and small labels. No 9px text.
- IBM Plex Mono with tabular numerals for identifiers, counts, time values, and provenance; Inter for reading text.
- Semantic gray, attention, and conflict red reserved for healthy, attention, and conflict states.
- Managed-key / server-decrypted trust carried by icons plus tooltips/accessibility labels in navigation and settings, with explicit text in provenance.

## Stack and Component Map

- **Entry:** `desktop/App.tsx` mounts the NSH window (`Window id="main"`) with `desktop/src/app/shell.tsx` inside; it registers the self-hosted fonts from `desktop/assets/fonts/` and installs the in-process `/api/*` transport from `desktop/src/api/index.ts`.
- **Tokens and shell config:** `desktop/theme.json` holds the light/dark semantic colors, radii, and font variables; `desktop/nsh.json` names Inter / IBM Plex Mono, the overlay shadow, appearance, and window defaults. Components never carry a second palette.
- **Primitives:** `desktop/src/ui/*` (`Panel`, `Button`, `Icon`, `TextInput`, `Select`, `Badge`, `StatusStamp`, `Tabs`, `Dialog`, `EmptyState`, `Toast`, scroll helpers, `SessionRow`) wrap `nsh` and `nsh/base` controls with the console vocabulary below.
- **Navigation and state:** `desktop/src/app/router.ts` is the signal router; `cloud-state.ts` holds shared cloud status and refresh state; `shell.tsx` renders the 208px rail, 48px header, theme toggle, Sync action, and horizontal narrow-window navigation.
- **Screens:** `desktop/src/screens/overview.tsx`, `library.tsx`, `session.tsx`, `studio.tsx`, `shares.tsx`, `cloud.tsx`, `settings.tsx`; presentation models live in `desktop/src/console/*`.
- **Studio:** `desktop/src/studio/*` holds the workbench, inspector, reader, diff view, attachments, branch board, share panel, and cloud panels over the ported domain modules in `desktop/src/lib/*`.
- **Backend bridge:** `desktop/ext/sivtr-native` is the Rust `nshm` extension that talks to the local daemon (protocol 8) and decodes MessagePack record blobs; the `/api/*` handlers in `desktop/src/api/*` preserve validation, allowlists, and projections in-process.
- **Public share pages:** `deploy/cloudflare-share` is the separate Cloudflare Worker hosting read-only public links; it carries its own HTML conversation renderer and share token stylesheet.

## Colors

The palette is a neutral console ground with one monochrome action accent and one semantic conflict color.

### Primary
- **Console Contrast** (#0A0A0A in light, #FAFAFA in dark): primary actions, focus rings, text caret, active tabs, and the selected-row marker. It is the only action accent; there is no chromatic brand color.

### Secondary
- **Healthy Gray** (#3F3F46): synced and clean states only — status badges and the clean/connected chip.
- **Attention Contrast** (#18181B): pending, missing-session, and managed-key attention states only.
- **Conflict Red** (#B91C1C): conflict state, failed actions, and destructive confirmations only. It is the single semantic color, never a decorative accent.

### Neutral
- **Console Ground** (#FAFAFA): page background and scrollbar track. This is the Tailwind `paper` token.
- **Data Surface** (#FFFFFF): panels, table rows, toolbars, dialogs, menus, inputs, and selects. This is the Tailwind `card` token.
- **Raised Surface** (#F4F4F5): row hover, selection wash, toolbars, and code strips. This is the Tailwind `surface` token.
- **Black Rail** (#0A0A0A): the navigation rail, dialog scrim at 40%, and text selection.
- **Ink** (#0A0A0A): titles, body text, and values on light surfaces.
- **Muted Gray** (#737373): column heads, field labels, secondary metadata, and inactive text.
- **Rule Gray** (#E5E5E5): all hairline borders, cell dividers, and quiet control strokes.

**The Signal Budget Rule.** Contrast is action and selection; red carries conflict and destructive intent only. Semantic color never decorates a neutral surface.

**The Declared Trust Rule.** Carry the managed-key / server-decrypted boundary in rail-footer and settings icons with tooltip/accessibility labels, and state `managed / server-decrypted` explicitly in provenance; never imply zero-knowledge or unbreakable privacy.

## Dark Mode

The console ships light, dark, and system themes through NSH `setColorScheme` from the toolbar toggle (System -> Light -> Dark). `desktop/nsh.json` sets `appearance: "system"`, `desktop/theme.json` owns both palettes, and the theme choice is applied natively by the host. All colors resolve through the shared semantic tokens so no component maintains a second dark palette.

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

**The One Token Rule.** Components use the same semantic classes in both themes; only the token values in `desktop/theme.json` change. Do not add component-specific theme overrides.

**The No-Flash Rule.** Theme state is resolved by NSH before the first frame (`appearance` + `theme.json`); no loading shell may change width or color during startup.

## Typography

**Display Font:** Inter (with ui-sans-serif, system-ui, sans-serif fallbacks)
**Body Font:** Inter (same fallback stack)
**Label/Mono Font:** IBM Plex Mono (with ui-monospace, SFMono-Regular, monospace fallbacks)

Both families are self-hosted as WOFF2 files in `desktop/assets/fonts/` and registered before the first frame in `desktop/App.tsx`; `desktop/nsh.json` names them for the native Tailwind theme. Inter stays quiet and direct; IBM Plex Mono makes identifiers and measurements authoritative rather than decorative. No type in the app exceeds 20px, and nothing is set below 10px.

### Hierarchy
- **Display** (600, 20px, 1.4, -0.025em): Overview primary metric values; session detail titles use 18px semibold with wrapping.
- **Headline** (600, 16px, 1.5): dialog titles and error-state headings.
- **Title** (600, 14px, 1.43): page header and panel/section headers.
- **Row title / body** (400–500, 12–13px, 1.33–1.5): session titles and row titles at 13px medium; navigation, buttons, turn text, descriptions, and form labels at 12px; long-form settings help at 11px muted.
- **Metadata** (400, 11px, IBM Plex Mono, tabular): call numbers, counts, time values, generations, source, durations, tokens, paths, and provenance values.
- **Label** (400, 10px, 0.04–0.08em tracking, uppercase): panel section labels, table column heads, chips, and trust stripes only.

**The Tabular Data Rule.** Identifiers, counts, generations, durations, time values, and provenance values use IBM Plex Mono with tabular numerals; Inter owns everything meant to be read as prose.

**The No Micro-Type Rule.** Nothing is set at 9px. 10px is reserved for uppercase mono labels, chips, and table heads; anything a user reads as a value or sentence is 11px or larger.

## Layout

At md and wider (window width >= 768pt) the shell is a fixed `208px` black rail beside the content column, implemented in `desktop/src/app/shell.tsx`. Primary navigation is Overview, Library, Studio, Shares, Cloud, and Settings. Library is active for the Library route and session detail; Studio is active for Studio. The sticky toolbar is 48px tall (`h-12`) with a rule-gray bottom border; panel headers are 44px (`h-11`); the below-md horizontal icon nav is 40px (`h-10`). Main content is capped at 1500px with 12px side padding rising to 16px at md+.

The header keeps the 14px page title, a clickable cloud status chip (bordered, uppercase mono, semantic tone), the theme toggle, and one primary Sync button with an icon and visible "Sync" label. There is no redundant search icon; search lives in Library.

Page rhythm is 16px (`gap-4` / `space-y-4`); dense tables stay compact.

- **Overview:** one hierarchy — a primary 4-cell stats row (20px mono values) with a secondary compact strip (active days, duration, findings, tokens); then a two-column grid on xl: left wide column holds the Activity chart (readable date labels, accessible figure label) and Recent sessions; right 360px rail holds Sync and one combined Library map panel (Providers + Workspaces sections).
- **Library:** full-height split with a 240px Workspaces rail (`xl:grid-cols-[240px_minmax(0,1fr)]`), one toolbar with search and shared Select controls, a summary/active-filter strip, and one table panel. Below xl the rail collapses into the toolbar workspace select.
- **Session detail:** `xl:grid-cols-[minmax(0,1fr)_360px]` gap-4. Left panel: header with back, 18px wrapping title, call number meta and status, primary Open Studio action; a visible-label metadata strip; images; readable conversation. Right Details panel: hairline-separated Provenance, Sharing, and Local storage sections.
- **Shares:** single Shares panel with count strip, table matching Library typography, compact stacked rows below md, and shared empty state.
- **Cloud:** one top Cloud library panel (status badge, flat remote-vs-device summary, one primary action, or a compact instructive disconnected state with the `sivtr sync init` command); below it Queue and Connection panels on xl. No giant circles, dashed connectors, or duplicated offline badges.
- **Settings:** full-width `lg:grid-cols-[220px_minmax(0,1fr)]`; sticky section nav panel (Cloud, Object storage, Credentials, Capture, Editor & hotkey, MCP & embedding, Local archive) and a sticky action bar (config status + Save settings primary, Retry on error). Form rows use a two-column label/control pattern capped to a readable width; diagnostics, maintenance actions, and offloaded sessions live together under Local archive.

**The Persistent Grid Rule.** Selecting a workspace updates the Library query in place inside the same grid; opening evidence never pushes a lifted object or changes the surrounding layout.

## Elevation & Depth

Surfaces are flat at rest. Depth exists only for transient overlays: dialogs, dropdown menus, and tooltips use one ambient token. The selected row's 2px contrast inset marker is an inset accent, not a lift. Panels, rows, toolbars, and the inspector carry no shadow.

### Shadow Vocabulary
- **Overlay** (`box-shadow: 0 8px 24px rgba(15, 23, 42, 0.12)`): the single ambient lift for dialogs, dropdowns, and tooltips.
- **Selection marker** (`box-shadow: inset 2px 0 0 0 rgb(var(--accent))`): a flat 2px contrast accent at the left edge of the selected workspace row and active filter chip.

**The Ambient-Only Rule.** Static surfaces stay shadowless; the overlay token belongs to transient layers only.

## Shapes

Corners are small and functional: 3px on chips, badges, and the rail monogram; 5px on buttons, inputs, selects, nav items, and menus; 8px on the transient dialog only. One-pixel rule-gray borders and dividers do the structural work. Panels and rows are square-edged and flush; no surface is tilted, dressed with corner marks, or given a card-like lift. Decorative circles, dashed connectors, and gradients are not part of the system.

## Components

### Panels
- **Primitives:** `Panel` (`border border-rule bg-card`, square, no shadow), `PanelHeader` (44px, px-4, 14px muted icon, 14px semibold title, 11px mono meta, right-side actions), `PanelBody`, and `PanelLabel` (10px uppercase mono muted).
- **Rule:** never nest a bordered card inside a Panel. Use `divide-y divide-rule` for rows, `border-t border-rule` for footers, `bg-surface` for toolbars/code strips, or plain spacing. Panels are separated by 16px.

### Buttons
- **Shape:** 5px radius; 32px default height, 28px small variant with 12px text, 32px square icon variant.
- **Primary:** contrast fill (`accent`) with inverse text (`accent-ink`), 12px horizontal padding — one main action per area (header Sync, Open Studio, Save settings, Sync now, Share). Hover drops to 90% opacity.
- **Outline:** card fill, rule border, ink text, raised-surface hover. Destructive outline actions use a danger border/text and a Dialog confirmation. **Ghost:** transparent with ink text and a raised-surface hover wash.
- **Focus / Disabled:** 2px accent ring with 1px paper offset; 50% opacity and no pointer events when disabled. Icon-only buttons carry an `accessibilityLabel` plus tooltip.

### Inputs & Fields
- **Style:** 32px height, 5px radius, rule-gray border, card fill, 10px horizontal padding, 12px ink text; dense filters use 28px. Caret is accent.
- **Focus:** 2px accent ring with a 1px paper offset. Disabled fields are not-allowed at 50% opacity.
- **Selects:** all native selects go through the shared `Select` wrapper (chevron, same geometry and focus ring) — no ad hoc select classes.

### Badges & Status Stamps
- **Shared chip vocabulary:** 3px radius, 1px border, 10px uppercase mono with 0.06em tracking, 6px/2px padding, 12px icon; square-edged and flat. Default chips are `bg-surface text-muted`; verified uses healthy, warning uses attention, danger uses conflict red.
- **StatusStamp:** `CHECK`, `BOTH`, `BOTH*`, `LOCAL`, `N/A` with the full state exposed through tooltip and accessibility label; labels are not shortened at narrow widths.

### Tables
- **Library table:** sticky 10px uppercase mono header; fixed tracks for call number (68px, never truncated), title `minmax(220px,1fr)` so titles keep room at 1280pt, truncating workspace `minmax(56px,0.2fr)`, source (52px), records, duration, tokens, cloud stamp, compact updated time (78px), and arrow; 13px medium titles with 11px mono metadata and mobile subtitle; 4px/8px cell padding. Below lg rows collapse to a compact title + mono subtitle.
- **Overview compact table:** ID, title with mono subtitle, state stamp, arrow.
- **Shares table:** matches Library header and type scale; status shown as Badge; below md rows collapse to icon/status/ID stack with an icon action button.
- **Rows:** flat, square-edged, rule dividers at 70%, hover/focus wash with `bg-surface`; workspace rail selected rows use the 2px inset contrast marker plus wash.

### Empty States & Dialogs
- **EmptyState:** shared icon tile (square, surface fill), 13px medium title, 12px muted description, optional action (e.g. Clear filters, Browse library, Retry).
- **ConfirmDialog:** Dialog-based confirmation with title, description, Cancel, and confirm action; destructive confirmations use the danger outline treatment. `window.confirm` is not used in shared pages.

### Conversation (Session detail)
- The session detail in `desktop/src/screens/session.tsx` renders the native conversation view: 24px mono filter chips with counts, 28px mono row filters, 13px record titles, 11px mono refs/times, and 10–11px mono input/output blocks on surface fills inside capped scroll areas with hairline borders. The public share Worker keeps its own server-rendered HTML with the same part labels, filter groups, and light/dark tokens, and is not styled by the desktop app.

### Inspector / Details Panel
- One right-hand Details panel with 44px header and hairline-divided sections: Provenance (explicit `managed / server-decrypted` trust line plus session id, source path, revision, lineage), Sharing (scoped read-only links with Create share and revoke/detach actions), and Local storage (clear copy plus Remove local copy behind a ConfirmDialog).

### Navigation
- **Style:** black rail with white text at 65%, 32px items, 5px radius, 12px labels, and Lucide 14px icons. Below md the labels become compact square icon chips in the 40px horizontal nav; active chips use ink on paper.
- **State:** active rail item is a 10% white wash with full white text and `accessibilityState.selected`; hover raises inactive items to a 5% white wash.

### Trust Indicators
- **Rail footer:** icon-only KeyRound, Database, and GitBranch links at 14px; white/45 idle, white/5 hover, with tooltips and accessibility labels carrying labels and the generation value.
- **Settings rows:** icon plus mono value only in the rail footer; `managed` and `server` labels are exposed through tooltip/accessibility label, and Settings copy states that secrets are never returned to the console.
- **Provenance:** the visible prose statement of the trust boundary remains `managed / server-decrypted`.

**The Native Primitive Rule.** Use NSH views (`nsh`) and `nsh/base` controls through the shared `desktop/src/ui/*` wrappers, and signals/resources for state; do not hand-roll base UI primitives or costume controls.

## Do's and Don'ts

### Do:
- **Do** keep the 208px rail at md+ and replace it with the horizontal icon nav below md.
- **Do** keep the 48px toolbar, 44px panel headers, 16px section rhythm, and 28–32px controls.
- **Do** use `Panel` / `PanelHeader` for every page surface and hairline-divided sections inside panels.
- **Do** mark selected workspace rows with the 2px contrast inset marker and a `surface` wash.
- **Do** use the shared chip vocabulary for Badges and StatusStamps, and the shared `Select` wrapper for native selects.
- **Do** carry trust through rail-footer and settings icons with tooltip/accessibility labels, and state `managed / server-decrypted` explicitly in provenance.
- **Do** keep long paths, source ids, and hashes inside their panel: NSH wraps long unbroken text in a constrained box, and truncating `Text` children in `flex-row` containers carry `shrink`/`flex-1`.

### Don't:
- **Don't** add publish, share-web, group, backup, or old sync surfaces.
- **Don't** imply zero-knowledge or unbreakable privacy in copy or badges.
- **Don't** nest bordered cards inside panels or repeat ad hoc `border border-rule bg-card` wrappers.
- **Don't** set text below 10px or use 10px for prose and values; 10px is for uppercase mono labels, chips, and table heads.
- **Don't** use giant rounded icon circles, dashed connector lines, gradients, or 3xl hero numbers.
- **Don't** spell out rail-footer labels inline where the icon and tooltip already carry them.
- **Don't** replace NSH primitives or `desktop/src/ui/*` wrappers with bespoke controls.
- **Don't** color non-state UI with semantic red; reserve it for conflict, failure, and destructive confirmations.

**The No Legacy Surface Rule.** Publish, share-web, group, backup, and old sync surfaces are removed; this console is the single management surface.
