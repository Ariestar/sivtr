# Product

<!-- impeccable:product-schema 1 -->

## Platform

desktop

## Stack

Native Shell (NSH 0.11.0) desktop app: TSX UI in `desktop/` with a Rust `nshm` extension (`desktop/ext/sivtr-native`) bridging the local daemon over protocol 10. `desktop/src/ui/*` provides the console primitives over NSH views; `desktop/theme.json` owns the light/dark tokens; `desktop/src/api/*` validates local requests in-process before forwarding them to the local daemon protocol. Build and verify from `desktop/` with `nsh check`, `nsh test`, `nsh build`, `nsh run`, and `nsh package`; on Windows install NSH with `scoop install nsh`. Public hosted share pages remain a separate Cloudflare Worker in `deploy/cloudflare-share`. The packaged app resolves the `sivtr` CLI via `SIVTR_BIN`, a sibling binary, repo `target/debug|release` ancestors, or `PATH`.

The Rust CLI, TUI, and `sivtr-core` are the capture, storage, search, version and sync layer. The NSH desktop app is the human-facing ADE over that local work model.

## Users

- Developers who direct several local AI coding agents and terminals in parallel and want one foreground place to think and act.
- Teams and individuals who need to preserve work history, cite exact prior turns, and share an authorized snapshot across tools or devices.
- People who want their work record to remain useful without babysitting agents, manually curating threads, or exposing private history.

## Product Purpose

sivtr is an **attention-first ADE**: one foreground work, a peripheral view of background activity, and explicit human decisions. The product should make starting work and returning to unfinished work immediate; the default screen should not require learning execution protocol details.

Success means a developer can keep one thing in focus while agents, terminals and checks run in the background; return to a draft or reading position without reconstructing context; and choose when to look deeper without being forced out of the current task.

## Positioning

An attention-first local workbench, not a cloud-first session archive and not a generic chat front end. Threads are durable work channels; Versions and Turns are reliable content snapshots; Runs, terminals and activities are local execution; references are explicit handoffs; the desktop shell is arranged around attention.

The product owns the interface between a developer's attention and a larger set of parallel workers. It does not try to replace every agent runtime or forge. Capture, sharing and remote memory remain supporting capabilities, not the organizing principle of the desktop.

## Operating Context

- Threads can mix agent turns, terminal records and referenced material; execution state stays node-local and may change rapidly.
- Multiple participants can run on one Thread only in non-overlapping working directories. Subagents and terminals appear as observed activities when their source exposes relationships.
- Users work across terminals, provider-native clients, T3 Code and multiple devices; import and continuation should meet work where it already happens.
- Background work must remain observable without interrupting the foreground action. Only human decisions, failures and explicitly watched results belong in the Needs You flow.
- The default shell is Navigator (foreground work switcher), Conversation Surface (current work) and one Live graph (peripheral topology of agents, subagents, terminals and tool calls). Peek is a side view; promotion to a temporary centered focus is explicit. Terminal, Changes and expanded graph are reached from the same graph/side summary, never a parallel tab strip. Version graphs and protocol configuration are advanced surfaces.
- Local privacy is a boundary: a local-only source requires a local-only destination through the write transaction, and a read-only Git/Terminal view never executes arbitrary configured filters or unrelated processes.

## Capabilities and Constraints

- One foreground Thread at a time; the Navigator presents stable project/work structure plus a separate Needs You queue and a quiet Working summary.
- The center is the Conversation mainline; there is no persistent Conversation/Terminal/Changes tab strip. Inline delegation, the compact Live graph and expanded graph are three scales over the same Activity data. Terminal and Changes are objects reached through the graph or side summary and focused temporarily with Back.
- Conversation mainline shows user/assistant intent and compact delegation/results; raw tool traces stay in Live graph/Peek.
- Connect agent discovers installed local CLIs/ACP adapters with a read-only sign-in probe, then saves a local Execution profile and fills provider/command/cwd without storing credentials or consent. Execution remains explicit: absolute working directory, ACP argv, consent and MCP stdio configuration are validated. One-time consent is never saved in execution profiles. Advanced fields stay hidden behind settings until needed.
- Handoffs are explicit and fixed: references are rendered as redacted previews with a digest before sending; a fresh independent session is used. Local-only provenance is checked at commit, not only at planning.
- The NSH app uses native views and `nsh/base` controls through shared `desktop/src/ui/*` primitives; state is held in signals/resources, not DOM queries. Do not hand-roll base UI controls.
- Legacy Space/session compatibility layers are removed. The active routes are work (`home`), Inbox/Tasks, history/threads, terminal history, replica and settings; advanced Thread actions live behind More/History rather than the default header.
- CLI workflows remain usable for capture and automation; desktop manages the human work experience.

## Brand Commitments

- Product name: `sivtr`.
- Voice: precise, calm, technical, and direct; never cute or busy.
- Avoid claims of zero-knowledge or unbreakable privacy; explain managed-key/server-side decryption where relevant.
- Do not describe the product as a Thread version workspace, cloud library, or AI marketplace in user-facing copy.
- Prefer plain status words to decorative metrics, and silence over unnecessary notifications.

## Evidence on Hand

- Rust workspace and CLI, including Thread/Version/Turn/Run, local activity and attention APIs, ACP execution, terminal capture and references.
- Native NSH desktop app in `desktop/`, NSH packaging workflow for Windows/Linux/macOS, and headless App test suite.
- Public share Worker in `deploy/cloudflare-share/`.
- `sivtr-core` archive, provider adapters, BM25/search evaluation, and workset/reference models.
- Local-only reference and Git read-only regression tests; process tree and terminal ownership tests.
- Documentation site in `docs-site/`.
- Real S3/R2/MinIO smoke tests remain optional; do not imply they have run.
