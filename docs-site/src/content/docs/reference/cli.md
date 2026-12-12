---
title: CLI Reference
description: Command syntax, subcommands, options, providers, selectors, and examples.
---

This page documents the public CLI surface. The source of truth is `src/cli/`; run `sivtr --help` and `sivtr <command> --help` for installed-version help.

## Top-level

```bash
sivtr [COMMAND]
sivtr --all              # with bare TTY: also select remote mounts on open
```

With no command:

- **TTY** → multi-source workspace browser (Source / Sessions / Dialogues / Content).
- **Piped stdin** → same as `sivtr pipe`: write to the unified archive and open the external editor.

## run

```bash
sivtr run <COMMAND> [ARGS...]
```

Runs a command, captures combined stdout/stderr, reports the exit status, saves the capture to the unified archive, and opens it in the external editor.

```bash
sivtr run cargo test
sivtr run git status --short
```

## pipe

```bash
sivtr pipe
```

Reads stdin and opens it. Piping directly to `sivtr` is equivalent:

```bash
cargo build 2>&1 | sivtr
```

## import

```bash
sivtr import sessions --provider claude-ai <PATH>
sivtr import sessions --provider chatgpt <PATH>
sivtr import archive <PATH>
sivtr import history --shell bash [PATH]
```

The `sessions` subcommand imports a Claude.ai or ChatGPT JSON/ZIP export into
the unified archive. `history` imports an existing bash/zsh/fish/PowerShell
history file as one unbound `history-<shell>` session of commands (no output);
`--limit` keeps only the most recent commands, and re-importing replaces it. `archive` restores a JSON export produced by
`sivtr export sessions --format json`, including session metadata, records,
usage, and starred state; imported sessions use a protected synthetic source
path so later provider sync does not delete them.

## init

```bash
sivtr init <TARGET>
```

Supported targets:

| Target | Purpose |
| --- | --- |
| `powershell` | Install Windows PowerShell hook |
| `pwsh` | Alias for PowerShell integration |
| `bash` | Install Bash hook |
| `zsh` | Install Zsh hook |
| `fish` | Install Fish hook |
| `nushell` / `nu` | Install Nushell hook |
| `tmux` | Install tmux picker binding |
| `linux-shortcut` | Generate Linux desktop/terminal picker launcher |
| `macos-shortcut` | Generate macOS Terminal/LaunchAgent picker launcher |

## copy

```bash
sivtr copy [MODE] [SELECTOR] [OPTIONS]
```

Command-block modes:

| Mode | Meaning |
| --- | --- |
| no mode | Copy input plus output |
| `in` | Copy input |
| `out` | Copy output |
| `cmd` | Copy bare command |

Aliases:

| Alias | Expands to |
| --- | --- |
| `sivtr c` | `sivtr copy` |
| `sivtr ci` | `sivtr copy in` |
| `sivtr co` | `sivtr copy out` |
| `sivtr cc` | `sivtr copy cmd` |

Common options:

| Option | Meaning |
| --- | --- |
| `--ansi` | Copy ANSI-decorated text when available |
| `--pick` | Open the interactive picker |
| `--print` | Print copied text after copying |
| `--regex <PATTERN>` | Keep lines matching regex |
| `--lines <SPEC>` | Keep selected 1-based lines |

Input-capable modes also support:

| Option | Meaning |
| --- | --- |
| `--prompt <TEXT>` | Rewrite the copied input prompt |

Examples:

```bash
sivtr copy
sivtr copy 3 --print
sivtr copy --prompt ":"
sivtr copy in 2..4
sivtr copy out --pick --regex panic
sivtr copy cmd --pick
```

## copy agent provider sessions

```bash
sivtr copy <PROVIDER> [MODE] [SELECTOR] [OPTIONS]
```

Providers come from the `AgentProvider` registry (not a hand-written CLI list):

| Provider | Command |
| --- | --- |
| Codex | `sivtr copy codex` |
| Claude Code | `sivtr copy claude` |
| Cursor | `sivtr copy cursor` |
| OpenCode | `sivtr copy opencode` |
| OpenClaw | `sivtr copy openclaw` |
| Hermes | `sivtr copy hermes` |
| Grok | `sivtr copy grok` |
| Pi | `sivtr copy pi` |

Modes:

| Mode | Meaning |
| --- | --- |
| no mode | Last completed user + assistant turn |
| `in` | Last user message |
| `out` | Last assistant reply |
| `tool` | Last tool output |
| `all` | Whole parsed session |

Agent copy options include all common copy options plus:

| Option | Meaning |
| --- | --- |
| `--session <N|ID>` | Select the Nth newest selectable session, or match an id/id prefix |

Examples:

```bash
sivtr copy claude
sivtr copy claude out --print
sivtr copy cursor out --print
sivtr copy hermes out --print
sivtr copy grok out --print
sivtr copy claude --session 2
sivtr copy codex 2..4
sivtr copy codex out --pick
sivtr copy opencode all --lines 1:20
sivtr copy pi tool --regex error
```

## diff

```bash
sivtr diff <LEFT> <RIGHT> [OPTIONS]
```

Compares two recent command blocks from the current shell session. Each selector must resolve to exactly one block.

Content options:

| Option | Meaning |
| --- | --- |
| `--output` | Compare output text. This is the default. |
| `--block` | Compare input plus output |
| `--input` | Compare input with prompt |
| `--cmd` | Compare bare command text |

View option:

| Option | Meaning |
| --- | --- |
| `--side-by-side` | Show a two-column text view |

Examples:

```bash
sivtr diff 1 2
sivtr diff 3 1 --block
sivtr diff 2 1 --side-by-side
```

## search

```bash
sivtr search <TARGET> [QUERY] [OPTIONS]
```

Searches captured terminal records and supported AI workspace sessions. The target chooses where to search; filters choose which records match. A plain-text positional `QUERY` (no regex) ranks the source by BM25 relevance and becomes the default sort; `--match` optionally bounds the set with a regex first.

Targets:

| Target | Meaning |
| --- | --- |
| `terminal[/<session>[/<record>[/p<part>]]]` | Terminal command records |
| `agent[/<session>[/<turn>[/p<part>]]]` | All registered AI/agent records |
| `codex` / `claude` / `cursor` / `opencode` / `openclaw` / `grok` / `hermes` / `pi` / `qoder` `[/<session>[/<turn>[/p<part>]]]` | One provider's records |
| `<origin>:<target>` | Named remote or other local workspace origin, for example `desk:terminal` or `docs:codex/4` |

Use `*` for wildcard path segments, for example `terminal/*/3` or `pi/*/*`. Origins come from `sivtr share accept --as <alias> ...` or local workspace names listed by `sivtr ws list`.

Options:

| Option | Meaning |
| --- | --- |
| `QUERY` | Plain-text search query; BM25 ranks the source by these terms (no regex). Default sort becomes `relevance`. |
| `--match <REGEX>`, `-m <REGEX>` | Case-insensitive regex that bounds the set before relevance ranking |
| `--semantic` | Rank with the configured embedding service |
| `--hybrid` | Fuse BM25 and embedding ranks with reciprocal rank fusion |
| `--exclude <REGEX>`, `-v <REGEX>` | Case-insensitive exclusion filter applied after matches are found |
| `--in <FIELD>`, `-i <FIELD>` | `content`, `title`, `session`, `input`, `output`, `command`, or `all`; default is `content` |
| `--kind <KIND>` | Part kind filter: `prompt`, `command`, `user`, `assistant`, `tool`, `tool_call`, `tool_result`, `skill`, `thinking`, `output`, or `error` |
| `--status <STATUS>` | `success`, `failure`, or `unknown` |
| `--exit-code <CODE>` | Exact terminal process exit code |
| `--min-duration <DURATION>` | Minimum command duration, e.g. `500ms`, `2s`, `1m` |
| `--max-duration <DURATION>` | Maximum command duration |
| `--sort <SORT>` | `newest` (default), `relevance` (default with a `QUERY`), `oldest`, `duration`, `duration-asc`, `exit-code`, or `exit-code-asc` |
| `--cwd <PATH>` | Workspace directory used to resolve records |
| `--since <TIME>` | Only include records at or after this time |
| `--until <TIME>` | Only include records at or before this time |
| `--last <DURATION>` | Recent time window, e.g. `30m`, `2h`, `7d` |
| `--latest <N>` | Return the latest N matching records before final sort. Defaults to `5` when neither `--latest` nor `--limit` is set (relevance sort ranks the whole set and skips the recency window). |
| `-l, --limit <N>` | Maximum result groups to print (hard ceiling after latest/sort) |
| `--exclude-current`, `--other` | Exclude the current agent session from agent searches |
| `--json` | Alias for `--format workset` |
| `--refs` | Alias for `--format refs`; prints refs, one per line |
| `--format <FORMAT>`, `-f <FORMAT>` | `full`, `timeline`, `compact`, `md`, `refs`, or `workset`; terminal stdout defaults to `full`, piped stdout defaults to `workset` |

When stdout is piped and no explicit format is selected, WorkSet commands emit WorkSet JSON for the next command. Use `--refs` or `-f timeline` only at the final display step.

Time filters accept RFC3339 timestamps, Unix seconds/milliseconds, relative durations like `30m`, `2h`, `7d`, and aliases such as `today`, `yesterday`, `tomorrow`, `this morning`, `this afternoon`, `this evening`, `tonight`, and `now`.

Examples:

```bash
sivtr search terminal --status failure --latest 1 --json
sivtr s terminal "docker pull failed" --latest 20 --refs
sivtr s terminal -m "panic|failed" -v "example|sample" --since today --refs
sivtr s terminal -m "panic|failed" | sivtr filter @ -v "demo" -i title -f timeline
sivtr search agent --match "TODO|failed|next step" --since yesterday --format md
sivtr search pi --since today --sort oldest --format timeline
sivtr search pi/019e5941 --match "cargo test" --format compact
sivtr search terminal/session_13104/3 --format workset
```

## eval

```bash
sivtr eval [OPTIONS]
```

Benchmarks retrieval quality against golden queries: freezes the current workspace records into a snapshot, then ranks the corpus per query and reports recall@k / precision@k / MRR / NDCG@k. See [`docs/retrieval-eval.md`](https://github.com/Ariestar/sivtr/blob/main/docs/retrieval-eval.md) for the methodology and measured results.

| Option | Meaning |
| --- | --- |
| `--k <K>` | Evaluation depth (default `5`) |
| `--sort <SORT>` | Sort strategy to benchmark (default `newest`) |
| `--method <METHOD>` | `bm25`, `semantic`, or `hybrid` (default `bm25`; semantic methods require `[embedding]`) |
| `--snapshot <PATH>` | Frozen eval snapshot file (queries + corpus JSON) |
| `--create-snapshot <PATH>` | Dump current workspace records into a new snapshot (queries start empty) |
| `--export <DIR>` | Write `qrels.txt` and `results.txt` (trec_eval format) into this directory |
| `--json` | Emit the report as JSON |

Example workflow:

```bash
sivtr eval --create-snapshot snap.json   # then edit snap.json: add labeled queries { name, query, relevant: [...] }
sivtr eval --snapshot snap.json --sort relevance --json
```

## filter

```bash
sivtr filter [SOURCE] [OPTIONS]
```

Filters a source or piped WorkSet with the same shared WorkSet filter surface used by `search`. If `SOURCE` is omitted it defaults to `@`, meaning WorkSet JSON from stdin.

Options:

| Option | Meaning |
| --- | --- |
| `--parts` | Select matching part anchors instead of preserving the input anchor granularity |
| `--match <REGEX>`, `-m <REGEX>` | Case-insensitive content filter |
| `--exclude <REGEX>`, `-v <REGEX>` | Case-insensitive exclusion filter |
| `--in <FIELD>`, `-i <FIELD>` | `content`, `title`, `session`, `input`, `output`, `command`, or `all` |
| `--kind <KIND>` | Part kind filter: `prompt`, `command`, `user`, `assistant`, `tool`, `tool_call`, `tool_result`, `skill`, `thinking`, `output`, or `error` |
| `--status <STATUS>` | `success`, `failure`, or `unknown` |
| `--exit-code <CODE>` | Exact terminal process exit code |
| `--min-duration <DURATION>` | Minimum command duration |
| `--max-duration <DURATION>` | Maximum command duration |
| `--sort <SORT>` | `newest`, `oldest`, `duration`, `duration-asc`, `exit-code`, or `exit-code-asc` |
| `--cwd <PATH>` | Workspace directory used to resolve records |
| `--since <TIME>` / `--until <TIME>` / `--last <DURATION>` | Time filters |
| `--latest <N>` | Return the latest N matching anchors before final sort |
| `-l, --limit <N>` | Maximum result anchors to print |
| `--exclude-current`, `--other` | Exclude the current agent session from agent searches |
| `--json` | Alias for `--format workset` |
| `--refs` | Alias for `--format refs` |
| `--format <FORMAT>`, `-f <FORMAT>` | `full`, `timeline`, `compact`, `md`, `refs`, or `workset` |
| `--save <NAME>` | Save the result WorkSet as `@name` |

Examples:

```bash
sivtr search terminal --json | sivtr filter @ -m error --refs
sivtr filter terminal --status failure --refs
sivtr filter @last --parts --kind tool_result --refs
```

## var

```bash
sivtr var <COMMAND>
```

Manages named WorkSet variables.

| Command | Meaning |
| --- | --- |
| `set <name> [source]` | Save a source or piped WorkSet as `@name` |
| `list` | List saved variables with item counts and creation time |
| `rm <name>` | Remove one saved variable |
| `merge <name> <source>...` | Merge sources into a saved variable, deduplicating by anchor |
| `drop <name> <source>...` | Remove source anchors from a saved variable |
| `cleanup` | Remove all saved variables |

Examples:

```bash
sivtr var set ctx @last
sivtr filter terminal -m panic --json | sivtr var set failures
sivtr var list
sivtr var merge ctx @failures @last[1]
sivtr var drop ctx @noise
```

## nav

```bash
sivtr nav <SOURCE> <MOTION> [OPTIONS]
```

Moves WorkSet anchors deterministically through record/part/session structure. `nav` does not default-expand children; child movement must specify a 1-based index with `>N`.

Motion tokens compose left-to-right:

| Token | Meaning |
| --- | --- |
| `<` | Parent. Part/line to record; record to containing session records. |
| `>N` | Nth child, 1-based. Record children are its parts. |
| `+N` | Next sibling by N at the current level. |
| `-N` | Previous sibling by N at the current level. |
| `[A..B]` | Sibling window at the current level, relative to the current anchor. |
| `~` | Containing session records. |

Options:

| Option | Meaning |
| --- | --- |
| `--cwd <PATH>` | Workspace directory used to resolve records |
| `--json` | Alias for `--format workset` |
| `--refs` | Alias for `--format refs` |
| `--format <FORMAT>`, `-f <FORMAT>` | `full`, `timeline`, `compact`, `md`, `refs`, or `workset` |

Examples:

```bash
sivtr nav @hit '<' --refs
sivtr nav @hit '>1' --refs
sivtr nav @hit '<+1>1' --refs
sivtr nav @hit '<[-2..+2]' --refs
sivtr nav @hit '~' --refs
```

Use `zoom` for simple neighboring record context. Use `nav` when the exact movement path matters.

## show

```bash
sivtr show <SOURCE> [OPTIONS]
```

Prints a workspace ref or WorkSet source such as `@last`, `@name`, or `@`.

Ref syntax:

```text
source/session[/record-or-turn[/p<part>]]
```

Options:

| Option | Meaning |
| --- | --- |
| `--cwd <PATH>` | Workspace directory used to resolve sessions |
| `--json` | Alias for `--format workset` |
| `--refs` | Alias for `--format refs` |
| `--full` | Alias for `--format full` |
| `--format <FORMAT>`, `-f <FORMAT>` | `full`, `timeline`, `compact`, `md`, `refs`, or `workset` |

Examples:

```bash
sivtr show claude/<session-id>
sivtr show claude/<session-id>/3
sivtr show claude/<session-id>/3/p7 --json
sivtr show terminal/current/2
sivtr show desk:terminal/session_42/3/p1 --full
sivtr show @last --full
sivtr show @ctx -f timeline
```

## zoom

```bash
sivtr zoom [SOURCE=@last] [OPTIONS]
```

Expands each target WorkRecord with neighboring records from the same session. Defaults to `@last` when no source is given.

Options:

| Option | Meaning |
| --- | --- |
| `-C, --context <N>` | Records before + after each anchor (default `1`) |
| `--before <N>` | Records before each anchor |
| `--after <N>` | Records after each anchor |
| `--cwd <PATH>` | Workspace directory used to resolve sessions |
| `--json` | Alias for `--format workset` |
| `--refs` | Alias for `--format refs` |
| `-f, --format <FORMAT>` | `full`, `timeline`, `compact`, `md`, `refs`, or `workset` |
| `--save <NAME>` | Save the expanded set as a named WorkSet var |

```bash
sivtr zoom                        # expand @last
sivtr zoom claude/<session>/3 -C 2
sivtr zoom @failures --before 2 --after 0 --refs
```

## work

```bash
sivtr work <COMMAND>
```

Traverses workspace sessions, records, and parts without printing full content — marker-level output you can pipe into other commands.

| Command | Meaning |
| --- | --- |
| `sessions [SOURCE]` | List terminal and agent sessions in the current workspace |
| `records <SOURCE>` | Turn sessions or saved variables into event-level refs |
| `parts <SOURCE>` | Extract only useful inputs/outputs from matching events |

Common flags: `--provider <NAME>` filter, `--cwd <PATH>`, `--json`, `--refs`, `--save <NAME>`.

```bash
sivtr work sessions
sivtr work records codex/ --refs
sivtr work parts @last --kind output --save out_parts
```

## serve

```bash
sivtr serve <COMMAND>
```

Manages the local remote-memory daemon. Share and remote commands auto-start it when needed.

| Command | Meaning |
| --- | --- |
| `start` | Start the daemon in the background |
| `stop` | Stop the running daemon cleanly |
| `restart` | Restart the daemon |
| `enable` | Start the daemon automatically at login |
| `disable` | Stop starting the daemon automatically at login |
| `status` | Show daemon identity and runtime state |
| `logs` | Print the daemon log path |
| `foreground` | Run the daemon in the foreground |

```bash
sivtr serve start
sivtr serve status
sivtr serve enable
sivtr serve logs
sivtr serve stop
```

## share

Capability-based sharing of encrypted session history.

```bash
sivtr share register --device <NAME> [--remote <URL>] [--key-file <PATH>]
sivtr share create --scope <SCOPE> [--to <DEVICE>] [--expires <TTL>] [--id <ID>]
sivtr share create --refs <REF...|@workset> [--to <DEVICE>] [--expires <TTL>]
sivtr share attach <CAPABILITY_ID> [--remote <URL>] [--key-file <PATH>]
sivtr share accept <URL|CAPABILITY_ID|INVITE> [--as <ALIAS>] [--remote <URL>] [--key-file <PATH>]
sivtr share refresh [CAPABILITY_ID] [--remote <URL>] [--key-file <PATH>] [--json]
sivtr share revoke <CAPABILITY_ID> [--service <URL> --token <TOKEN>]
sivtr share list [--json]
sivtr share device list [--remote <URL>] [--json]
sivtr share device revoke <DEVICE> [--remote <URL>] [--force] [--json]
sivtr share prune-expired [--json]
sivtr share create --to peer [--expires <TTL>] [--refs <REF...|@workset>]
sivtr share grants
sivtr share revoke --peer <PEER>
```

Scopes are `all`, `session:<id>`, or `provider:<name>`. `--refs` accepts one or more WorkRefs or a saved `@workset`; hosted links keep the exact record/part selection, and device shares receive a synthetic `cap-*` excerpt containing only those records/parts. Use either `--scope` or `--refs`. The TUI `s` shortcut goes finer: a marked dialogue/block selection, including marks across sessions, is uploaded as a record-level bundle. Without `--to`, `share create` uploads an encrypted bundle to the share service and prints a browser-only `https://sivtr.pages.dev/s/cap-web-...` link; that link cannot be attached. With `--to`, it creates a device capability on the configured cloud remote, which the recipient attaches and fetches into its local cache. Revocation stops new fetches and removes hosted links; copies already downloaded remain local.

Hosted links and device capabilities are recorded in `shares.json`; the web **Shares** page lists and revokes both. `share accept` dispatches all three received forms: a hosted URL is printed for manual opening in a browser and is never imported, a capability id imports the device capability, and a peer invite with `--as <alias>` creates the workspace mount. Shares created from `--scope` or `--refs` are live: the daemon republishes them after each capture pass, and `share refresh` does it on demand. A refresh keeps the hosted URL and the device capability id, bumps the revision, and is skipped when the selection did not change. `share device list` shows recipient keys registered on the remote; `share device revoke` removes one and refuses live capabilities unless `--force` is passed. `share prune-expired` revokes locally expired hosted links and device capabilities. `share create --to peer`, `share grants`, and `share revoke --peer` own the P2P workspace share; `remote` only manages mounts.

## acp

```bash
sivtr acp proxy -- <agent-command> [args...]
```

Runs an ACP agent behind a recording proxy. The proxy forwards JSON-RPC
between the client (stdin/stdout) and the agent unchanged, and writes every
`session/update` notification to `<SIVTR_HOME>/acp/<session>/updates.jsonl`
with a small `summary.json` (title, cwd). The `acp` provider then exposes
those sessions as `acp/<session>/<record>` refs.

To capture a client, replace its agent command with the proxy wrapper:

```bash
# before: my-agent --flag
# after:
sivtr acp proxy -- my-agent --flag
```

This works for any ACP client (Zed external agents, T3 ACP providers, or a
custom client) and any ACP-speaking model, so there is one capture path
instead of per-editor storage adapters. The proxy adds nothing to stdout;
diagnostics go to stderr.

## group

A group is a named set of devices that share workspace memory with each other.

```bash
sivtr group create <NAME> [--workspace <PATH>] [--share-name <NAME>]
sivtr group invite <GROUP> [--expires <TTL>] [--max-uses <N>]
sivtr group join <INVITE> [--workspace <PATH>] [--share-name <NAME>] [--no-redact]
sivtr group list
sivtr group members <GROUP>
sivtr group remove <GROUP> <PEER>
sivtr group rename <GROUP> <NEW_NAME>
sivtr group leave <GROUP>
sivtr group sync <GROUP>
```

`create` shares the workspace from `--workspace` (default: the current workspace) and makes this device the roster owner. `invite` prints the invite key on stdout (status goes to stderr); pass that key to `join`. `join --workspace <PATH>` and non-interactive joins append that workspace to the group's contributions, so running join again in another workspace adds it. A bare interactive join opens a picker whose final selection replaces the contribution set, so unchecking an already-contributed workspace withdraws it. The group name is the ref segment (`team:terminal/...`), so members can query it like any other origin:

```bash
sivtr s team:terminal --latest 5
```

## remote

```bash
sivtr remote <COMMAND>
```

Names a peer share in the current git workspace (like `git remote`). The name is the left side of `name:path` refs.

| Command | Meaning |
| --- | --- |
| `list` | List remotes in the current workspace |
| `remove <NAME>` | Remove a local remote name (grant remains until the owner revokes it) |
| `rename <NAME> <NEW>` | Rename a remote in this workspace |
| `test <NAME>` | Reachability + authorization probe |

```bash
sivtr share accept --as desk <invite-key>
sivtr remote test desk
sivtr remote list
sivtr s desk:terminal --status failure --latest 5 --refs
sivtr show desk:agent/<session>/3 --full
sivtr remote rename desk bob-desk
sivtr remote remove desk
```

## peer

```bash
sivtr peer <COMMAND>
```

| Command | Meaning |
| --- | --- |
| `list` | List known peer identities |
| `forget <PEER>` | Forget a peer and remove all local remotes and grants involving it |

```bash
sivtr peer list
sivtr peer forget <peer>
```

## origin

```bash
sivtr origin <COMMAND>
```

One rename path for every addressable source — a name is either a local workspace alias or a remote mount, unified through an origin registry.

| Command | Meaning |
| --- | --- |
| `rename <NAME> <NEW_NAME>` | Rename a local workspace alias or a remote mount; both kinds resolve through the same command |

```bash
sivtr origin rename docs knowledge
sivtr origin rename desk alice-desk
```

## workspace

```bash
sivtr workspace [list]
sivtr ws list
```

Lists known local workspaces and their origin labels for `name:body` refs (for example `docs:codex/4`). Alias: `sivtr ws`.

```bash
sivtr ws list
```

Exact syntax for every remote subcommand is above. For the model, setup path, and safety defaults, see [Remote Access](/usage/remote-access/). For a teammate scenario, see [Remote collaboration memory](/playbooks/remote-collaboration-memory/).

## mcp

```bash
sivtr mcp serve
sivtr mcp install [OPTIONS]
sivtr mcp uninstall [OPTIONS]
sivtr mcp print-config <claude|cursor|codex>
```

Read-only MCP server for agent hosts, plus one-shot host registration.

### serve

Runs the MCP server on stdio:

```bash
sivtr mcp serve
sivtr mcp serve --idle-exit 60
```

`--idle-exit <SECS>` makes the server exit after that many seconds with no tool calls; the host respawns it on the next tool use, so an idle server never lingers (each agent session otherwise keeps one alive until it exits). `0` = stay alive until the host closes stdin. The same value can be set globally with the `[mcp] idle_exit_secs` config key, which defaults to `60` (idle exit on; set `0` to disable); the CLI flag wins over the config.

Tools:

| Tool | Purpose |
| --- | --- |
| `sivtr_search` | Search terminal/agent memory; supports `desk:...` origins. Same bounds as CLI search (`latest=5` by default). |
| `sivtr_show` | Expand a ref or WorkSet handle |
| `sivtr_zoom` | Neighboring record context |
| `sivtr_filter` | Narrow `@last` / `@name` / a source |
| `sivtr_status` | Version, hooks, providers, daemon, `ws` local origins, remotes, vars |
| `sivtr_usage` | Token usage, model pricing, and unpriced-event warnings |
| `sivtr_stats` | Archive activity, quality, and usage statistics |
| `sivtr_session_export` | Export a session to one provider's native store |
| `sivtr_session_fork_at` | Copy a session prefix into a new session |
| `sivtr_session_fork` | Replay a session into a new ACP agent session |
| `sivtr_session_resume` | Resume an ACP session and send one prompt |
| `sivtr_session_import` | Import a provider-native transcript |
| `sivtr_session_delete` | Delete a session, optionally with its native files |

### install / uninstall

Writes or removes the sivtr MCP entry in agent host config (same idea as `codegraph install`):

```bash
sivtr mcp install -y                      # detect installed hosts, global
sivtr mcp install -p claude,cursor -l global
sivtr mcp install -p claude -l local      # project .mcp.json
sivtr mcp uninstall -p all -y
```

| Flag | Meaning |
| --- | --- |
| `-p, --provider` | Provider host(s): `claude`, `cursor`, `codex`, `opencode`, `openclaw`, `grok`, `hermes`, `pi`, `qoder`, `qodercn`, `gemini`, `qwen`, `goose`, or `all`. Omit to detect installed hosts. |
| `-l, --location` | `global` (default) or `local` |
| `-y, --yes` | Non-interactive |

Install locations (registry-driven; paths are host defaults):

| Target | Global path |
| --- | --- |
| Claude Code | `~/.claude.json` → `mcpServers.sivtr` |
| Cursor | `~/.cursor/mcp.json` → `mcpServers.sivtr` |
| Codex | `~/.codex/config.toml` → `[mcp_servers.sivtr]` |
| OpenCode | OpenCode MCP config → `mcp.sivtr` |
| OpenClaw | OpenClaw config → `mcp.servers.sivtr` |
| Grok | Grok config TOML → MCP entry |
| Hermes | Hermes YAML → `mcp_servers.sivtr` |
| Pi | Pi config → `mcpServers.sivtr` |
| Qoder / Qoder-CN | Qoder settings.json → MCP entry |
| Gemini | Gemini settings.json → `mcpServers.sivtr` |
| Qwen | Qwen settings.json → MCP entry |
| Goose | Goose config.yaml extensions → MCP entry |

Registered command is always:

```text
sivtr mcp serve
```

### print-config

Print a snippet without writing files:

```bash
sivtr mcp print-config claude
sivtr mcp print-config cursor
sivtr mcp print-config codex
sivtr mcp print-config grok
sivtr mcp print-config goose
```

MCP is not a full CLI mirror. Interactive, write, and capture commands stay on the CLI. Strategy still lives in the `sivtr-memory` skill.

## version

```bash
sivtr version [--verbose]
```

Prints the Sivtr version. Use `--verbose` to diagnose which binary is running and whether it differs from the local debug build in the current repository.

```bash
sivtr version
sivtr version --verbose
```

Verbose output includes:

- package version;
- binary path;
- current working directory;
- debug/release profile;
- git commit and build time when available;
- detected repo root;
- local `target/debug/sivtr` binary status;
- a warning when a different global binary is being used inside the repo.

## doctor

```bash
sivtr doctor [--fix] [--json]
```

Diagnoses the installation and environment: binary, config, session logs, shell hooks, provider session counts, clipboard, and available updates.

| Option | Meaning |
| --- | --- |
| `--fix` | Attempt to repair detected problems automatically |
| `--json` | Machine-readable JSON output |

```bash
sivtr doctor
sivtr doctor --fix
sivtr doctor --json
```

## update

```bash
sivtr update
```

Self-updates to the latest GitHub release: downloads the matching platform asset, verifies its SHA256, and replaces the binary in place.

```bash
sivtr update
```

## setup

```bash
sivtr setup
```

One-command setup for a fresh install: detects the environment, installs shell hooks, registers the MCP server with detected agent hosts, installs the `sivtr-memory` skill when missing, initializes encrypted cloud backup, and runs a smoke test. The backup remote comes from `SIVTR_CLOUD_REMOTE`; otherwise setup offers a local `file://` remote under `<SIVTR_HOME>/cloud`. Equivalent to running `sivtr init`, `sivtr mcp install`, the skill install, `sivtr sync init --remote <URL>`, and `sivtr doctor` step by step.

```bash
sivtr setup
```

## config

```bash
sivtr config [COMMAND]
```

Subcommands:

| Command | Meaning |
| --- | --- |
| `show` | Show config path and content |
| `init` | Create default config |
| `edit` | Open config in editor |

If no config subcommand is provided, `show` is used.

## hotkey

```bash
sivtr hotkey [COMMAND]
```

Subcommands:

| Command | Meaning |
| --- | --- |
| `start [--chord <CHORD>] [--provider <PROVIDER>]` | Start Windows global hotkey daemon |
| `status` | Show daemon status |
| `stop` | Stop daemon |

If no hotkey subcommand is provided, `status` is used.

Examples:

```bash
sivtr hotkey start
sivtr hotkey start --chord alt+y
sivtr hotkey start --provider claude
sivtr hotkey status
sivtr hotkey stop
```

## usage

```bash
sivtr usage daily [--provider <PROVIDER>] [--since <DATE>] [--until <DATE>] [--breakdown] [--json]
sivtr usage statusline [--provider <PROVIDER>] [--since <DATE>] [--until <DATE>]
sivtr usage session <PROVIDER/SESSION> [--json]
```

Reports raw token usage and catalog-priced costs from the archive. Prices are
computed with integer microdollars; unknown models and incomplete price data
are reported as `unpriced`, never estimated.

## stats

```bash
sivtr stats [--provider <PROVIDER>] [--since <DATE>] [--until <DATE>] [--json]
```

Reports session/record counts, activity days and hours, projects, outcomes,
secret findings, starred sessions, and usage totals.

## storage

```bash
sivtr storage status [--json]
sivtr storage vacuum [--dry-run]
sivtr storage prune-cache [--include-bm25] [--apply] [--json]
```

Reports the bytes under the sivtr home: the archive database and its WAL
sidecars, derived caches, saved WorkSets, workspace session logs, and
everything else. `vacuum` compacts `archive.db` and reclaims free pages;
`prune-cache` removes legacy parsed-session caches that current builds no
longer write. Add `--include-bm25` to select BM25 indexes, which search
rebuilds on demand. `vacuum` runs by default and previews with `--dry-run`;
`prune-cache` previews by default and deletes only with `--apply`. Session
sources and saved WorkSets are never deleted.

`status` also reports an archive copy left at the home root by older layouts;
`sivtr doctor` detects it, and `doctor --fix` migrates it into `cache/` when
that path is free.

## sync

```bash
sivtr sync init --remote <URL> [--key-file <PATH>]
sivtr sync now [--remote <URL>] [--key-file <PATH>] [--prune]
sivtr sync status [--remote <URL>] [--key-file <PATH>]
sivtr sync doctor [--remote <URL>] [--key-file <PATH>]
sivtr sync retention --days <N> [--apply] [--json]
sivtr sync key export <PATH> [--key-file <PATH>]
sivtr sync key import <PATH> [--key-file <PATH>]
sivtr sync rekey [--key-file <PATH>] --yes
sivtr sync upgrade --yes
```

Synchronizes the local archive with an encrypted cloud library. The remote URL is `file://<path>` or `s3://<bucket>/<prefix>`. `init` creates the library key and registers this device key. `now` pushes changed sessions, refreshes missing sessions from the remote catalog, and optionally reclaims cached sessions that are absent from the remote. `status` compares local and remote session state and prints the last automatic sync outcome. `doctor` writes, reads, lists, and deletes a real probe object at `<remote-prefix>/_sivtr/probe-<16 hex digits>`; the bucket policy must allow list, get, put, and delete under the configured prefix. It reports backend reachability, object count, and stored bytes. `retention` lists or offloads local sessions older than `--days` after verifying their remote copy; without `--apply` it only reports candidates. `init` runs the same probe before saving settings. `sync key export` writes an offline backup of the 32-byte library key; `sync key import` installs one into a new home. Both refuse to overwrite an existing key file. `sync rekey` re-encrypts every remote session and chunk under a freshly generated library key, keeps the old key as `<key>.bak`, and rolls the catalog back if the new key cannot be installed. `sync upgrade` opts existing settings into zstd writes; run it only after every device sharing the remote runs this release.

History is exported as canonical JSONL, chunked, compressed, encrypted with AES-256-GCM, and stored under content hashes. The encrypted catalog is written last, so an interrupted sync leaves the previous generation readable.

To exercise a real S3-compatible bucket, set `SIVTR_TEST_S3_URL` (plus `SIVTR_TEST_S3_REGION`, `SIVTR_TEST_S3_ENDPOINT`, and standard AWS credential env vars when needed) and run `cargo test -p sivtr --test cloud_integration`. The test seeds two device homes, pushes both into one bucket, and verifies a third home restores both sessions.

## session

```bash
sivtr session star <PROVIDER/SESSION>
sivtr session unstar <PROVIDER/SESSION>
sivtr session tag <PROVIDER/SESSION> <TAG> [--json]
sivtr session untag <PROVIDER/SESSION> <TAG> [--json]
sivtr session tags <PROVIDER/SESSION> [--json]
sivtr session list [--starred] [--json]
sivtr session list [--provider <NAME>] [--workspace <PATH>] [--project <NAME>]
                    [--query <TEXT>] [--since <DATE>] [--tag <TAG>] [--limit <N>] [--json]
sivtr session list --cloud [--query <TEXT>] [--limit <N>] [--json]
sivtr session offload <PROVIDER/SESSION> [--json]
sivtr session restore <PROVIDER/SESSION> [--json]
sivtr session resolve <PROVIDER/SESSION> [--policy take-remote|keep-local]
sivtr session delete <PROVIDER/SESSION> --yes
sivtr session forget <PROVIDER/SESSION> --yes
sivtr session prune --days <N> [--apply] [--keep-starred]
sivtr session recall <PROVIDER/SESSION>
sivtr session diff <LEFT> <RIGHT> [--json]
sivtr session health [--fix] [--json]
sivtr session offloaded [--json]
```

Star labels are stored in the archive and survive subsequent source syncs. Tags are lowercase local labels, restored by `import archive`, and the `--tag` filter is local-only. Local `session list` filters by provider, workspace, project, metadata query, tag, and activity date, and is bounded by `--limit` (default 50). `--cloud` browses the remote catalog without downloading bodies and marks each row `local`, `cloud`, or `offloaded`; provider/workspace/project/since filters are local-only. `restore` hydrates any catalog session on demand. `resolve` handles a conflict reported by pull: `take-remote` overwrites the local copy; `keep-local` leaves it. `delete` removes the session locally and from the catalog, records a tombstone, and prevents an unchanged local copy from resurrecting it. `forget` and `prune` only hide local archive rows: native source and cloud copy stay, and an ignored session is re-ingested after its source changes. `recall` clears that marker. `diff` aligns two sessions by record index and reports added, removed, and changed records. `health` reports zero-record sessions, record-count drift, stale cursors, orphan embeddings, and ignored markers; `--fix` removes only the derived rows (cursors, embeddings) and recomputes record counts, leaving sessions, records, and labels untouched. Cursors of offloaded sessions are kept, and the command refuses to run when the archive needs a destructive schema rebuild — run `sivtr sync` first.

## export

```bash
sivtr export sessions [--source <PROVIDER/SESSION>] [--format json|jsonl|markdown|html] [--output <PATH>]
sivtr export sessions --jsonl --output sessions.jsonl
```

Exports one session or the archive without including secret values outside the
records already stored locally. HTML output escapes transcript text.

## audit

```bash
sivtr audit [--limit <N>] [--json]
```

Shows the local cloud/share audit trail: share create/revoke/attach, device registration, sync passes, retention offloads, and expired-share pruning.

## quality

```bash
sivtr quality secrets [--json]
```

Lists secret-pattern findings recorded during sync without storing or printing
the matched values.

## clear

```bash
sivtr clear [--all]
```

Clears current shell session logs. `--all` clears all recorded session logs and state files managed by `sivtr`.

## Shared syntax

See [Selectors and Filters](/reference/selectors-and-filters/) for recency selectors, `--session`, providers, `--regex`, `--lines`, `--ansi`, `--print`, and workspace refs.

