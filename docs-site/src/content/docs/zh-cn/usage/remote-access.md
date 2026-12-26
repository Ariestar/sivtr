---
title: 共享会话历史
description: 通过 capability 授权他人只读访问云端会话，并生成只读网页链接。
---

Sivtr 用 capability 共享云端会话。一个 capability 定义访问范围（`all`、单个 session、单个 provider 或记录级选择集）、有效期和接收设备。桌面端和 CLI 使用同一套 capability 模型。

## 创建托管共享

托管共享直接读取本地归档，把加密 bundle 上传到 sivtr 共享服务。不需要云同步、接收设备或自己的 R2 桶：

```bash
sivtr share create --scope session:<session-id> --expires 7d
```

`--scope` 支持 `all`、`session:<id>`、`provider:<name>`。`session:<id>` 也接受 TUI 中显示的短 id，前提是它只匹配一个归档会话。`--expires` 支持 `2h`、`1d`、`3d`、`7d`、`30d`。成功后 CLI 会输出 capability id 和只读网页链接：

```text
capability created: cap-xxxxxxxxxxxx
url: https://sivtr.pages.dev/s/cap-web-xxxxxxxxxxxx
```

CLI 需要设置 `SIVTR_SHARE_BASE_URL` 为公开共享域名；桌面端通过本机 daemon 创建托管链接，共享 origin 使用同一设置。

链接使用与桌面端 session 页相同的对话分组和设计 token 渲染授权范围内的对话。公开页面由独立的 Cloudflare Worker 渲染；查看者无需安装任何东西，也无需登录。共享服务使用托管密钥在服务端解密，因此不要把敏感内容放进共享会话。

## 分享选中的对话

在 TUI 中用 `Space` 标记对话或内容块（`v` 可标记区间），按 `s` 分享。标记可以跨多个 session；一条链接只包含这些记录，同一 session 中未选中的记录不会进入 payload。没有标记时，`s` 分享当前聚焦的整个 session。CLI scope 和 TUI 标记会先归一化成同一套记录级选择再上传，因此等价的选择会得到相同的对话内容。

公开页面按对话卡片分组展示记录，包含 user、assistant、thinking、skill、tool、result、shell、error 等 part 标签，并使用与桌面端 session 页相同的明暗 surface、rule、text 和 mono token。

云同步写入 zstd 压缩的 catalog 和 chunk。共享同一个 remote 的所有设备必须运行同一版本：只要其中一台用新格式发布过，旧版本设备就无法再读取该 remote。已有配置在运行 `sivtr sync upgrade --yes` 前不会推送；确认所有设备都已升级后再执行。

已有 remote 的升级步骤：

1. 每台设备先设 `[capture] cloud_push = false`，重启 daemon。
2. 所有设备升级到本版本。
3. 每台设备运行 `sivtr sync upgrade --yes`。
4. 再把 `cloud_push = true` 打开，重启 daemon。

## 实时刷新

用 `--scope` 或 `--refs` 创建的共享会保存这份选择。daemon 在每轮采集后重建，`sivtr share refresh [id]` 可以按需重建一条或全部 live 共享；选择没变化时跳过。

- 托管链接保持同一个 URL 和 revoke token，浏览器刷新即可看到新内容。
- 设备 capability 保持同一个 id 并递增 revision；接收方下次 `share attach` 时更新。
- 已过期或已撤销的共享不会刷新。
- 在 live 刷新之前创建的链接没有保存选择，保持冻结。

## 设备共享

云同步和已注册设备仍可用于设备到设备导入：

```bash
sivtr sync init --remote s3://bucket/prefix
sivtr sync now
sivtr share register --device my-laptop
sivtr share create --scope session:<session-id> --to my-laptop --expires 7d
```

拿到 capability 且持有对应私钥的设备，可以把授权范围内的 session 拉取到本机归档：

```bash
sivtr share attach cap-xxxxxxxxxxxx
```

附件是只读副本。拥有者撤销后，公开网页链接立即失效；已拉取到本机的副本仍保留在接收方归档中。

## 撤销共享

```bash
sivtr share revoke cap-xxxxxxxxxxxx
```

撤销会删除 remote 上的 capability 对象。未知、已撤销、已过期的 capability 只会返回拒绝页面，不渲染任何会话内容。

## 桌面端

**Shares** 页面列出呼出和接入的 capability，并可撤销。桌面端 session 的 **Create share** 默认创建托管只读链接，也可选择设备接收方流程；托管只读链接也可以通过 TUI 的 `s` 快捷键或 `sivtr share create` 创建。两边的范围、过期和撤销规则一致。

## 安全默认值

- 访问只读。
- 每个 capability 有明确范围和可选有效期。
- 撤销后公开网页链接立即失效。
- 共享服务使用托管密钥并在服务端解密；链接在过期或撤销前等同于 bearer 凭证。
- 通过 `share attach` 拉取的本地副本不会被远端撤销同步删除。

## 命令表

| 命令 | 用途 |
| --- | --- |
| `sivtr share register --device <name>` | 在 remote 上注册本机公钥 |
| `sivtr share create --scope <scope> [--to <device>] [--expires <ttl>]` | 默认托管链接；`--to` 走设备 |
| `sivtr share attach <capability-id>` | 把授权范围内的会话导入本机归档 |
| `sivtr share accept <url\|capability-id\|invite>` | 接收任意 share；peer invite 用 `--as <alias>` |
| `sivtr share refresh [<capability-id>]` | 从本地归档重建 live 共享 |
| `sivtr share revoke <capability-id>` | 删除 capability 并停止链接 |
| `sivtr sync now` | 推送本地会话并刷新云端 catalog |

完整语法见 [CLI Reference](/zh-cn/reference/cli/)。
