# Attention Shell — desktop product contract

The desktop app is an attention-first ADE, not a Thread management console.
Priorities: one foreground work; peripheral observation; human decisions only;
stable work memory; no configuration noise in the default surface.

## Three regions

| Region | Question | Primary content |
| --- | --- | --- |
| Navigator (left) | What should I attend to? | Needs you, projects/work threads, a quiet Working summary, History/Settings. |
| Surface (center) | What am I doing now? | Conversation, Activity, Terminal or Changes for the foreground Thread. |
| Radar (right) | What is happening around it? | Activity graph, Changes summary, Waiting; switches to Peek for one side object. |

## Interaction contract

- The left Navigator is the persistent work switcher. No separate Now/Inbox/Tasks
  navigation stack is the primary way to switch work.
- One Thread is foreground. `focusThread(id)` resets Surface and Peek; the list
  stays stable while background activity changes.
- Navigator groups threads by project/workspace. A request (`desk.requests`)
  appears in Needs you without mutating the project tree. Working is collapsed.
- Surface tabs: Conversation / Terminal / Changes. Clicking a Radar activity is
  **Peek** (right side only, never steals the main draft or scroll). Peek has
  Back and **Open in Surface** (`promotePeek`). Terminal activities open as a
  central Terminal Surface; non-terminal activities promote to Activity Surface.
- The right rail is independently collapsible. Version history is an advanced
  action, not a default graph competing with Activity.
- Composer default: prompt first, secondary footer selectors (Agent/Profile,
  Environment). Execution settings are hidden until requested; consent and
  reviewed references remain explicit. No execution/config fields in the default
  visual hierarchy.
- The mainline shows user/assistant messages and compact delegation summaries.
  Raw tool output and child traces stay in Radar/Peek, never as default mainline
  noise.
- Return stack keeps route, Surface, Activity, selection, reference handoff,
  page, version and scroll. Background polls never move focus or reorder work.
- Preserve keyboard: Cmd/Ctrl+K palette, sidebar toggle, history/back; Escape
  unwinds Peek → Activity Surface → Conversation/closing overlay.

## State ownership

`desktop/src/app/attention-controller.ts` is the single owner of foreground
Surface, promoted activity, terminal target and rail visibility. `attention-state.ts`
continues to own daemon snapshot, Inbox/return stack and per-Thread view memory.
Agents must not introduce competing focus/peek state or direct DOM navigation.

## Component boundary

- `screens/work-sidebar.tsx` (new): Navigator.
- `screens/thread-detail.tsx`: Thread Surface shell; minimal header, Surface tabs,
  concise mainline, modals for advanced work actions; mounts Radar.
- `screens/room-activity.tsx`: Radar/Peek, exports a central Activity detail view
  for the Activity Surface if needed.
- `screens/room-composer.tsx`: minimal prompt-first composer; advanced settings
  panel contains existing execution controls and references.
- `screens/threads.tsx`: `/threads` browser remains secondary history; `/home`
  becomes a focused work chooser/overview, not a second navigation sidebar.
- `app/shell.tsx`: mounts Navigator + Surface router + Toast/SelectionBar; no
  feature list as the main navigation.

## Durability

No backend schema changes are required for this shell refactor. All existing
server-authoritative operations (local-only references, consent, Run isolation,
profile fingerprints, Git read-only, terminal ownership) stay intact.
