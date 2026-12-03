---
title: Local-first 与隐私
description: sivtr 如何让 Agent memory、终端输出和 transcript 保持在本地用户控制之下。
---

`sivtr` 围绕本地 Agent memory 设计。终端输出、shell session log 和 Agent transcript 可能包含密钥、私有代码、凭据、内部 URL 和未完成推理。默认姿态是让这些数据留在原本产生它们的机器上。

## 默认本地

`sivtr` 读写本地文件和数据库：

- shell 集成产生的 shell session log；
- 统一 session archive（`archive.db`），包括一次性 terminal capture；
- provider 自己的 Agent transcript 文件或数据库；
- 统一 home（`~/.sivtr`）下的本地配置。

默认不提供托管 transcript 服务。

## 本地 archive

终端捕获和 Agent session 位于一个本地 SQLite archive（`cache/archive.db`），位于 sivtr 的 home 目录下。这个过程中没有任何数据离开本机：原生 session 文件仍是 source of truth，sync 引擎读取它们；当 session 在 archive 中缺失或过期时，按 session 寻址的加载会通过解析原生文件自愈。
## 显式远程分享

跨设备记忆访问同样是 opt-in。只有你创建 share（`sivtr share` / `share add`）、签发 invite（`share invite`），并且 peer 兑换之后，数据才会离开本机：

```bash
sivtr share                   # 交互式；只创建 share
sivtr share invite alice-desk # 单次 invite（stdout = bare key）
sivtr remote add desk <invite> # peer 在其 workspace 里给 remote 起名
```

远程访问是只读的。数据离开本机前默认脱敏（`--no-redact` 可关闭）。邀请会过期（默认 `10m`）。daemon 之间走加密 iroh。默认仍然本地优先：未登记的 origin 会报错。

完整指南见 [远程访问](/zh-cn/usage/remote-access/)。

## 浏览器只读共享

`sivtr share create` 是浏览器共享的边界：它创建带明确范围、可选有效期和接收方的 capability。capability 存在加密云端 remote 上，只读网页链接只渲染该范围内的会话。共享服务使用托管密钥在服务端解密，因此链接在过期或执行 `sivtr share revoke` 前等同于 bearer 凭证。原始 WorkSet、WorkRef、`cwd` 和 session path 仍留在本机。

完整指南见 [共享会话历史](/zh-cn/usage/remote-access/)。

## 剪贴板是输出边界

Copy 命令会把选中文本放入系统剪贴板：

```bash
sivtr copy out
sivtr copy claude out
```

请把剪贴板内容视为会被桌面环境和剪贴板管理器共享。敏感场景下可用 `--print` 先检查文本。

## 良好操作习惯

- 把 archive 当作源 transcript 对待：它包含同样的敏感文本，注意其存放位置和访问权限。
- 把内容粘贴到公开聊天、issue、托管 Agent 或外部 AI 工具前，先检查复制文本。
- 用 line 和 regex filter 只复制必要证据。
- 工具链使用 `--format json` / `--refs` search 输出时，也要记住 JSON content 可能包含敏感文本。
- 协作结束后优先用短寿命 invite，并用 `sivtr share revoke` 撤销 grant。

