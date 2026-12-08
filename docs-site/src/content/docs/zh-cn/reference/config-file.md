---
title: 配置文件
description: TOML 配置参考。
---

## 位置

`sivtr` 把配置放在统一 home 下（`SIVTR_HOME` 覆盖，否则 `~/.sivtr`）：

| 平台 | 当前路径 |
| --- | --- |
| 所有平台 | `~/.sivtr/config.toml` |

## 完整示例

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

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `command` | string | `""` | 编辑器命令。空值表示自动检测。 |

示例：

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

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `max_age_secs` | integer | `15` | archive 距上次同步多少秒后，查询会触发一次增量重同步。`0` 表示每次查询都重新列目录。 |

## share

```toml
[share]
expires = "7d"
```

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `expires` | string | `"7d"` | TUI `s` 快捷键创建链接的默认有效期。支持 `2h`、`1d`、`3d`、`7d`、`30d`。 |

## capture

```toml
[capture]
enabled = true
interval_secs = 60
cloud_push = true
cloud_pull = true
```

daemon 按此间隔扫描所有 provider 存储，把新 session 写入 archive；配置了云端同步时，
还会推送变化的 session，并拉取尚未 offload 的远端 session。小于 5 秒的值会提升到 5 秒。

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `enabled` | bool | `true` | daemon 运行时执行后台捕获。 |
| `interval_secs` | integer | `60` | 两次捕获之间的秒数。 |
| `cloud_push` | bool | `true` | 每次干净扫描后推送变化的 session。 |
| `cloud_pull` | bool | `true` | 推送后拉取尚未 offload 的远端 session。 |

## retention

```toml
[retention]
enabled = false
days = 30
keep_starred = true
```

启用后，daemon 在每轮后台 capture 结束、该轮没有 source 失败、且配置的云端 push 已完成时，
执行 `session prune --days <days> --apply`。只移除本地 archive 行：native source 和云端副本
保留，source 变化后 session 会重新导入。

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `enabled` | bool | `false` | 在后台 capture 时应用保留策略。 |
| `days` | integer | `30` | 移除至少这么多天无活动的 session；必须为正数。 |
| `keep_starred` | bool | `true` | 保留星标 session。 |

## embedding

```toml
[embedding]
endpoint = "https://api.openai.com/v1/embeddings"
model = "text-embedding-3-small"
api_key_env = "OPENAI_API_KEY"
batch_size = 64
```

semantic 和 hybrid 搜索必须显式配置 OpenAI-compatible embedding endpoint。
endpoint 必须使用 HTTPS；本地开发允许 loopback HTTP。`api_key_env` 为空时不发送认证 header。

## hotkey

```toml
[hotkey]
chord = "alt+y"
```

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `chord` | string | `"alt+y"` | `sivtr hotkey start` 使用的按键 |

## theme

```toml
[theme]
mode = "auto"
```

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `mode` | string | `"auto"` | TUI 配色方案：`auto`、`dark` 或 `light` |

`auto` 跟随终端背景（`COLORFGBG`，然后是 Windows 控制台调色板；macOS/Linux 再回退到系统外观），并根据终端能力选择 truecolor 或 ANSI 调色板。`dark` 和 `light` 强制调色板。未知值和拼写错误（如 `mode = "ligth"`）是硬错误。

## mcp

```toml
[mcp]
idle_exit_secs = 60
```

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `idle_exit_secs` | integer | `60` | 无工具调用多少秒后 stdio MCP server 退出；`0` 表示保持到宿主关闭 stdin。`sivtr mcp serve --idle-exit` flag 覆盖此值。 |

## pty_proxy

```toml
[pty_proxy]
enabled = true
```

| Key | 类型 | 默认值 | 含义 |
| --- | --- | --- | --- |
| `enabled` | boolean | `true` | 让 shell 运行在采集代理内并记录命令输出。 |

安装 `sivtr init <shell|all>` 或执行 `sivtr setup` 后，重启 shell 即开始捕获。旧配置缺少此字段时默认使用 `true`。要暂停捕获，通过 `sivtr config edit` 将其设为 `false`；安装、升级 hook 和重新运行 setup 都会保留显式关闭设置。切换开关后需要重启 shell。
