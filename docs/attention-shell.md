# Attention Shell — desktop product contract

The desktop app is an attention-first ADE, not a Thread management console.
Priorities: one foreground work; peripheral observation; human decisions only;
stable work memory; no configuration noise in the default surface.

## Three regions

| Region | Question | Primary content |
| --- | --- | --- |
| Navigator (left) | What should I attend to? | Needs you, projects/work threads, a quiet Working summary, History/Settings. |
| Surface (center) | What am I doing now? | Conversation mainline; an explicitly promoted Activity, Terminal, Changes or expanded Live graph temporarily focuses here. |
| Live graph (right) | What is happening around it? | One topology of agents, subagents, terminals and tool calls; Changes summary; Waiting; switches to Peek for one side object. |

## Interaction contract

- The left Navigator is the persistent work switcher. No separate Now/Inbox/Tasks
  navigation stack is the primary way to switch work.
- One Thread is foreground. `focusThread(id)` resets Surface and Peek; the list
  stays stable while background activity changes.
- Navigator groups threads by project/workspace. A request (`desk.requests`)
  appears in Needs you without mutating the project tree. Working is collapsed.
- The center is the Conversation mainline by default. It has no persistent
  Conversation / Terminal / Changes tab strip: Terminal, Changes and Activity
  are objects in the same work, not sibling destinations to switch between.
- The right rail is one **Live graph** over the Thread's Activity data. Root
  agents, subagents, terminals, tool calls and checks share the same graph,
  hierarchy and status vocabulary. Changes remains a compact side summary.
- There are three scales of the same graph: inline delegation summary in the
  conversation, the compact Live graph in the right rail, and an explicitly
  expanded Live graph in the center.
- Selecting any graph node is **Peek** (side rail only, never steals the main
  draft, scroll or Shell focus). Peek has Back, Close and **Open in Surface**
  (`promotePeek`). Promote temporarily focuses that node in the center with a
  Back-to-Conversation bar; it is not a persistent tab. Terminal nodes focus the
  owned terminal console with its input; Changes opens from its side summary.
- The right rail is independently collapsible. Version history is an advanced
  action, not a default graph competing with Live graph.
- Composer default: prompt first, Connect agent / secondary footer selectors.
  Execution settings are hidden until requested; consent and reviewed references
  remain explicit. No execution/config fields in the default visual hierarchy.
- Connect agent discovers local CLIs and ACP adapters (for example Claude Code,
  Codex, OpenCode, Cursor) with a short, read-only sign-in probe, then saves a
  local Execution profile and fills the ACP command/provider. It never installs
  silently, stores credentials, or grants consent; the user still checks consent
  and sends explicitly.
- The mainline shows user/assistant messages and compact delegation summaries.
  User prompts are quiet right-aligned bubbles; assistant replies are plain prose
  with muted author metadata; tool activity is one summary line (T3-inspired:
  `Ran 2 commands · Edited 1 file · 1 failed`) with a Details toggle. Raw tool
  output and child traces stay in Live graph/Peek, never as default mainline
  noise.
- A running turn streams as a compact `Working` row with a Stop action in the
  composer and the live Markdown reply; failed or stopped turns stay inline and
  can be dismissed. The composer is a rounded prompt-first card; execution
  settings remain hidden until requested.
- Return stack keeps route, Surface, Activity, selection, reference handoff,
  page, version and scroll. Background polls never move focus or reorder work.
- Preserve keyboard: Cmd/Ctrl+K palette, sidebar toggle, history/back; Escape
  unwinds Peek → focused Surface → Conversation/closing overlay.

## State ownership

`desktop/src/app/attention-controller.ts` is the single owner of foreground
Surface focus, promoted activity, terminal target and rail visibility.
`attention-state.ts` continues to own daemon snapshot, Inbox/return stack and
per-Thread view memory. Agents must not introduce competing focus/peek state or
direct DOM navigation.

## Component boundary

- `screens/work-sidebar.tsx` (new): Navigator.
- `screens/thread-detail.tsx`: Thread shell; minimal header, Back-to-Conversation
  focus bar, concise mainline, modals for advanced work actions; mounts Live
  graph.
- `screens/room-activity.tsx`: Live graph, Peek inspector, expanded graph and
  focused Activity/Terminal views.
- `screens/agent-connect.tsx` (new): local agent discovery and one-choice
  connection into an Execution profile.
- `screens/room-composer.tsx`: minimal prompt-first composer; advanced settings
  panel contains existing execution controls and references.
- `screens/threads.tsx`: `/threads` browser remains secondary history, and New
  Thread can record the local project folder; `/home` becomes a focused work
  chooser/overview, not a second navigation sidebar.
- `app/shell.tsx`: mounts Navigator + Surface router + Toast/SelectionBar; no
  feature list as the main navigation.

## Durability

No backend schema changes are required for the shell layout. The backend adds
one read-only `agent_catalog` operation for local CLI/ACP discovery and exposes
the existing local `workspace_path` on `thread_show` so a connected agent can
default to the Thread's project folder. All existing server-authoritative
operations (local-only references, consent, Run isolation, profile
fingerprints, Git read-only, terminal ownership) stay intact.
