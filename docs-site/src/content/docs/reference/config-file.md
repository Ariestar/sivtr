---
title: Config File
description: TOML configuration reference.
---

## Location

`sivtr` stores config under the single home (`SIVTR_HOME` override, else `~/.sivtr`):

| Platform | Current path |
| --- | --- |
| All | `~/.sivtr/config.toml` |

## Full example

```toml
[editor]
command = "nvim"

[sync]
max_age_secs = 15

[share]
expires = "7d"

[capture]
enabled = true
interval_secs = 60
cloud_push = true
cloud_pull = true

[hotkey]
chord = "alt+y"

[theme]
mode = "auto"

[mcp]
idle_exit_secs = 60

[embedding]
endpoint = "https://api.openai.com/v1/embeddings"
model = "text-embedding-3-small"
api_key_env = "OPENAI_API_KEY"
batch_size = 64

[pty_proxy]
enabled = true
```

## editor

```toml
[editor]
command = "nvim"
```

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `command` | string | `""` | Editor command. Empty means auto-detect. |

Examples:

```toml
command = "hx"
command = "nvim"
command = "vim"
command = "code --wait"
```

## sync

```toml
[sync]
max_age_secs = 15
```

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `max_age_secs` | integer | `15` | How stale the archive may be (seconds since the last sync) before a query triggers an incremental re-sync. `0` re-lists on every query. |

## share

```toml
[share]
expires = "7d"
```

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `expires` | string | `"7d"` | Default lifetime for links created by the TUI `s` shortcut. Accepts `2h`, `1d`, `3d`, `7d`, or `30d`. |

## capture

```toml
[capture]
enabled = true
interval_secs = 60
cloud_push = true
cloud_pull = true
```

The daemon scans every provider store on this interval, ingests new sessions
into the archive, and (when cloud sync is configured) pushes changed sessions and pulls remote sessions that are not offloaded.
Values below 5 seconds are raised to 5.

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | Run capture passes while the daemon is up. |
| `interval_secs` | integer | `60` | Seconds between passes. |
| `cloud_push` | bool | `true` | Push changed sessions after each clean scan. |
| `cloud_pull` | bool | `true` | Pull remote sessions that are not offloaded after each push. |

## retention

```toml
[retention]
enabled = false
days = 30
keep_starred = true
```

When enabled, the daemon applies `session prune --days <days> --apply` after each
background capture pass, once the pass has no source failures and any configured
cloud push has completed. Only local archive rows are removed: native sources and
cloud copies stay, and a changed source re-ingests the session.

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | Apply retention during background capture. |
| `days` | integer | `30` | Remove sessions inactive for at least this many days; must be positive. |
| `keep_starred` | bool | `true` | Keep starred sessions. |

## embedding
```toml
[embedding]
endpoint = "https://api.openai.com/v1/embeddings"
model = "text-embedding-3-small"
api_key_env = "OPENAI_API_KEY"
batch_size = 64
```

Semantic and hybrid search require an explicit OpenAI-compatible embeddings
endpoint. The endpoint must use HTTPS, except for loopback HTTP during local
development. If `api_key_env` is empty, no authorization header is sent.

## hotkey

```toml
[hotkey]
chord = "alt+y"
```

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `chord` | string | `"alt+y"` | Chord used by `sivtr hotkey start` |

## theme

```toml
[theme]
mode = "auto"
```

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `mode` | string | `"auto"` | TUI color scheme: `auto`, `dark`, or `light` |

`auto` follows the terminal background (`COLORFGBG`, then the Windows console color table, then desktop appearance on macOS/Linux) and picks the truecolor vs ANSI palette from terminal capability. `dark` and `light` force a palette. The key rejects unknown values and typos (e.g. `mode = "ligth"` is a hard error).

## mcp

```toml
[mcp]
idle_exit_secs = 60
```

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `idle_exit_secs` | integer | `60` | Seconds without tool calls before the stdio MCP server exits; `0` keeps it alive until the host closes stdin. The `sivtr mcp serve --idle-exit` flag overrides this. |

## pty_proxy

```toml
[pty_proxy]
enabled = true
```

| Key | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | boolean | `true` | Run the shell inside the capture proxy and record command output. |

After `sivtr init <shell|all>` or `sivtr setup`, restart the shell to begin capturing. Older configurations without this field use `true`. To pause capture, set it to `false` with `sivtr config edit`; hook installation, upgrades, and repeated setup preserve an explicit opt-out. Restart the shell after changing the setting.
