# 会话生命周期：细粒度管理

Status: draft, 2026-12-13. Superseded by [thread-model.md](thread-model.md) / [thread-prd.md](thread-prd.md); session-centric product surfaces and compatibility adapters were removed.

> 这是实现前的设计草案。当前操作、验收、示例和未完成项见 [Session Studio 实施任务](session-studio-tasks.md)。下文的目标命令、双写计划和 TUI resume 不代表本次实现。

Companion: [资源引用](uri.md)、[ADR 0002](adr/0002-cloud-teams-and-search.md)。

## 摘要

Sivtr 已经有 canonical identity、append-only event log、`fork_at`、ACP replay、native
resume、export、tags、加密云同步和 capability share。但 `fork` / `resume` / `cloud`
仍是粗粒度动词：

- fork 只有“复制前缀”和“重放进 ACP”两种实现，没有统一的 `ForkSpec`。
- resume 只走 provider-native `session/load`，返回的 updates 没有回写 archive。
- cloud 只有整库同步和一个全局 attachment 开关，没有 per-session replication policy。
- 删除、offload、forget、redaction 混在几个独立机制里，没有统一的可逆语义。

目标：**每个动词都有显式输入、输出、失败模式和回滚**。fork 的输入是 spec，resume
的输出是 run，cloud 的规则是 policy。

## 1. 先说实话：谁做过什么

不是“每个零件都没人做”，而是**这个组合没有形成产品**。

| 能力 | 已有实现 | 缺什么 |
| --- | --- | --- |
| checkpoint / fork | LangGraph time travel；Claude Code、Codex CLI 的 resume/fork 类命令；Cursor checkpoints；sivtr `fork_at` | 跨 provider、跨 terminal/agent 的统一对象；显式 spec |
| replay | Temporal、Restate、Inngest 的 durable execution；LangSmith、Langfuse、Phoenix 的 trace/dataset replay | 面向个人 session 的本地回放与 evidence |
| resume | 各 CLI 的 `resume`；tmux/mosh attach；Coder/DevPod 工作区恢复 | 跨 provider 语义、run 记录、side-effect 策略 |
| cloud | Dropbox/git 式同步；sivtr 加密 catalog | per-session policy、版本历史、可逆删除 |
| share | capability link、snapshot bundle | event range、redaction profile、ACL、审计 |
| capture / memory | Pieces、Rewind/Recall、shell history | 精细管理，而不只是“记得” |
| 多人/多 agent | CRDT 文档、IDE Live Share、agent framework | provider-neutral 的会话空间 |

结论（在调研范围内）：**本地优先、provider-neutral、event-addressable、带显式
fork/resume/sync/share spec、且治理可逆的 session manager，没有现成产品。**

Sivtr 的差异点不是“又一个 control plane”，而是把上述四件事放进同一个模型：

1. 一个 `WorkRef` 同时覆盖 terminal 和 agent session。
2. 一个 lineage DAG，跨 provider 记录 fork / resume / merge。
3. 每个 session 有自己的同步、保留、分享策略。
4. 删除、redaction、offload 都是可逆/可审计的 overlay，不改写历史。

## 2. 现状

### 已有

- `sessions.global_id` 是 canonical identity；`native_links` 保留 provider 原生 id。
- `session_events` / `session_captured_records` 是 append-only body。
- `fork_at` 在 event 边界复制前缀，父 session 不截断，relation = `fork`。
- `replay_into_agent` 把 session 渲染成 context，交给新的 ACP agent，父 session 不变。
- `acp::resume` 调 provider 的 `session/load`，只返回 updates，不写回 archive。
- `export_session` 写 provider native store，由 `session_exports` 记录归属。
- `session_tags`、`parent_global_id`、`relation`、`offloaded_sessions`、
  `ignored_sessions` 已经存在。
- cloud 走加密 catalog + content chunk；share 是 capability，附件默认开启。

### 缺口

- fork / resume 只有 TUI 和 MCP 入口，没有一等 CLI 命令，也没有 spec 类型。
- `replay_into_agent` 当前把 relation 写成 `resume`，但 TUI 菜单叫 `Fork`；命名需要统一。
- resume 的 updates 没有进入 archive，无法在事后搜索、分享、审计。
- 没有 `Run` 对象：一次 resume 的 provider、model、placement、lease、结果都不落库。
- 没有 `Checkpoint` 对象：只能按 event seq fork，不能按“工作区快照”恢复。
- 没有面向用户的 event-level 稳定地址；`WorkRef` 的 `index` 是 turn/record，
  `EventSeq` 只在内部使用。
- 没有 per-session `SyncPolicy`；`include_attachments` 是全局设置。
- 没有面向 session 的版本历史 / restore point；`offloaded_sessions` 只覆盖本地移除。
- 没有 share 的 event range、redaction profile、ACL、audit。
- 没有 trash / undo；删除只有 `delete` 和 tombstone 的局部实现。
- 没有 lease；两个设备可以同时对同一 session 发起 resume。

## 3. 三个心智模型

### 3.1 Fork 不是复制，是新头 + 共享不可变前缀

Event 和 attachment 都是 content-addressed。fork 只写新的 metadata、parent edge 和
prefix link；不复制 blob，不截断父 session。成本接近 O(metadata)。

```text
parent:  e1 e2 e3 e4 e5
              \
child:        e1 e2 e3        (new canonical id, parent edge at e3)
```

### 3.2 Resume 不是 reopen，是新 run

Resume 追加一条 `Run`，不修改历史 event。provider-native resume 只在该 provider
支持 `session/load` 且 native id 仍有效时可用；否则只能 replay transcript，不能假装
是原生续接。

```text
session
  ├─ run #1  capture   completed
  ├─ run #2  resume    completed   provider=claude  model=...
  └─ run #3  resume    running     provider=codex   lease=...
```

### 3.3 Cloud 不是 backup，是 replication policy

Cloud 是已上传 session 的 authoritative store（ADR 0002）。per-session policy 决定
“是否上传、保留多久、是否带附件、是否进团队空间”，不是第二个数据模型。

## 4. 粒度与地址

| 层 | 对象 | 地址 | 典型操作 |
| --- | --- | --- | --- |
| L0 | session | `source/session` | fork / resume / share / archive / delete / sync |
| L1 | turn / record | `source/session/index` | checkpoint / retry / truncate / comment |
| L2 | event | `EventSeq`（session 内 1-based） | inspect / redact / pin / replay |
| L3 | attachment | `sha256:<hash>` | attach / detach / download / GC |
| L4 | field | event + field path | redact / encrypt / hide |

地址沿用 [docs/uri.md](uri.md) 的 `[scope:]source/session/index[/p<n>]`，**不引入
`://`**。`WorkRef` 继续表示 turn/record 和 part；event 级操作使用独立的 `EventSeq`，
不把 event 塞进 `WorkAt`，避免破坏现有语义。

```text
codex/abc123/5          # L1：第 5 个 turn
codex/abc123/5/p2       # L1 + part
--at 42                 # L2：session 内第 42 个 event（CLI flag，不是 URI）
sha256:9f2c...          # L3：附件
```

## 5. 对象模型

### 5.1 已有表

| 对象 | 现有承载 |
| --- | --- |
| Session | `sessions` |
| Event | `session_events` |
| Captured record | `session_captured_records` |
| Native id | `native_links` |
| Attachment | `attachment_blobs` + `session_attachments` |
| Lineage（单父） | `sessions.parent_global_id` + `relation` |
| Tag | `session_tags` |
| 本地 offload tombstone | `offloaded_sessions` |
| 本地 forget tombstone | `ignored_sessions` |
| Export 归属 | `session_exports` |

### 5.2 目标新增

```text
Run
  run_id          UUIDv7
  session_id      canonical id
  kind            capture | resume | fork | import
  provider        claude | codex | ...
  model           optional
  placement       local | cloud | device:<id>
  status          running | completed | failed | cancelled
  started_at / ended_at
  lease_until / holder
  outcome         optional（exit code、test result、cost）
```

```text
Checkpoint
  checkpoint_id   UUIDv7
  session_id      canonical id
  at_event        EventSeq
  workspace       WorkspaceSnapshot（git tree + dirty diff + untracked manifest + env）
  label           optional
  created_at
```

```text
LineageEdge
  child_id        canonical id
  parent_id       canonical id
  relation        fork | resume | merge | subagent | import
  at_event        optional
  created_at
```

现有 `parent_global_id` / `relation` 可继续服务单父树；`LineageEdge` 为 merge 和未来
provider subagent 留出多父 DAG。迁移时先双写，再切换读取。

```text
Tombstone
  session_id
  scope           local-offload | local-forget | global-delete
  reason
  created_at
  replicated      bool
```

```text
SessionPolicy
  session_id
  sync_mode       local-only | encrypted-cloud | team:<id>
  retention       keep | days:<n> | forever
  versioning      off | on
  share_default   none | snapshot | live
  redaction       optional profile id
  revision        CAS
```

```text
AuditEntry
  id
  session_id
  op              fork | resume | checkpoint | share | sync | redact | delete | restore
  actor           local user / device / capability
  at
  details         JSON
```

## 6. 操作面

### 结构

- `fork at event | checkpoint`，可选 context window、attachments、provider/model。
- `split at event`：fork 后把后半段作为独立 session，原 session 不变。
- `merge`：先支持 `concat`（按时间拼接）和 `link`（只建关系），不做语义合并。
- `truncate after`：只影响新 run 的 context，不改历史；需要“删除历史”时走 redaction。
- `duplicate`、`archive`、`restore`、`alias`、`dedupe`。
- `link` 到 PR / commit / issue；反向 backlink。

### 状态

- `checkpoint` / `rewind`：rewind = fork at checkpoint + 移动当前 head 指针，父历史保留。
- `pause` / `suspend`：停止 live run，保留 lease 或释放 lease。
- `resume` 到 local / cloud / device；`handoff` 带权限和 context packet。
- `lease` / `renew` / `release`；`cancel`；`watch` / `notify`。

### 云

- per-session `SyncPolicy`；effective policy = session > tag > workspace > account。
- `selective sync`：只上传匹配 policy 的 session；local-only 永不上传。
- `version history` / `restore point`：按 catalog revision 恢复。
- `offload`：删本地行，cloud 保留；`restore` 重新 materialize。
- `forget`：本地忽略，native source 变化后可重新导入。
- `delete`：soft delete + cloud tombstone；引用计数归零后 purge blob。
- `rekey`、`quota`、`retention`、`device revoke`。

### 治理

- tags / collections / saved views；bulk ops。
- `ACL`：owner / commenter / viewer；capability 仍是唯一 share primitive。
- `redaction profile`：share/export/sync 时应用，不原地改 event。
- `retention`、`legal hold`、`audit log`。
- `trash` / `restore` / `purge`；所有破坏性操作可逆或需显式确认。

## 7. Spec

### 7.1 ForkSpec

```text
ForkSpec
  at:           end | event:<seq> | checkpoint:<id>
  context:      full | last:<n> | since:<checkpoint> | none
  attachments:  copy | drop
  provider:     same | <provider>
  model:        same | <model>
  cloud:        inherit | local-only | <policy>
  redaction:    none | <profile>
  title:        optional
```

语义：

- 总是创建新的 canonical id；父 session 永不修改。
- `at=end` 是普通 fork；`at=event` 是 rewind 的底层操作。
- `attachments=copy` 只复制 `session_attachments` link，blob 按 hash 共享；`drop` 不复制。
- `provider` / `model` override 只影响后续 run，不改变 prefix 的 provider 语义。
- `cloud=inherit` 继承父 session 的 effective policy；`local-only` 强制不上传。

### 7.2 ResumeSpec

```text
ResumeSpec
  from:          end | event:<seq> | checkpoint:<id>
  placement:     local | cloud | device:<id>
  runtime:       native | cross-provider | replay-only
  context:       rebuild | compact | as-is
  side-effects:  dry-run | apply
  concurrency:   lease | multi-run
```

语义：

- 追加 `Run`；不修改历史 event。
- `native` 仅当 provider 支持 `session/load` 且 native link 有效；否则报错，不静默降级。
- `cross-provider` 把 transcript 渲染进新 agent；这是一次新的 run，不是原生续接。
- `replay-only` 不启动 agent，只按记录重放 tool 输出；用于调试和回归。
- `side-effects=dry-run` 拒绝有副作用的 tool，或只返回计划；`apply` 需要显式确认。
- `concurrency=lease` 默认；`multi-run` 允许同一 session 多个并发 run，UI 必须可见。

### 7.3 SyncPolicy

```text
SyncPolicy
  mode:          local-only | encrypted-cloud | team:<id>
  retention:     keep | days:<n> | forever
  versioning:    off | on
  attachments:   include | strip
```

语义：

- `local-only`：不上传；cloud 上没有副本；换机不可恢复。
- `encrypted-cloud`：上传加密 catalog；local 是可重建 cache（ADR 0002）。
- `team:<id>`：通过 capability 进入团队 scope；成员读取 owner catalog。
- `attachments=strip`：只同步文本，附件留在本地；share/export 同样遵守。
- 冲突按 ADR 0002 的 catalog revision 处理，不用 last-writer-wins。

### 7.4 SharePolicy

```text
SharePolicy
  scope:         full | events:<a>..<b> | redacted:<profile>
  attachments:   include | strip
  access:        link | account | team:<id>
  ttl:           none | <duration>
  watermark:     bool
  audit:         bool
```

语义：

- `events:<a>..<b>` 只导出区间；越界报错。
- `redacted` 在 bundle 生成时应用 profile；原始 archive 不变。
- share 默认是 snapshot；`live` 需要 daemon 在线和 capability 刷新。
- revoke 立即失效；已下载的 snapshot 无法回收，UI 必须说明。

## 8. 语义与不变量

### 8.1 Fork

- 新 canonical id + parent edge + relation `fork`。
- 父 session 的 event、attachment、policy 不被修改。
- 新 session 的 `native_links` 延迟创建：只有真正 resume/export 时才产生 provider id。
- 复制 prefix 时不复制 run 的 lease；child 从 idle 开始。

### 8.2 Resume

- 只追加 run 和 event，不修改历史。
- 跨 provider 不做“原生续接”的承诺；UI 明确标 `replayed context`。
- 有副作用的 tool 必须有 idempotency key 或 dry-run；否则拒绝自动重放。
- resume 的 updates 必须写回 archive，否则 session 不可搜索、不可分享、不可审计。

### 8.3 并发

- fork 自由：DAG 允许多个子节点。
- resume 默认 lease：同一 session 同时只有一个 live run。
- metadata / policy 用 revision CAS；冲突返回当前 revision，不覆盖。
- 两设备同时 resume：默认第二个被 lease 拒绝；`multi-run` 时两个 run 都可见。

### 8.4 删除、offload、forget

| 操作 | 本地 | 云端 | native source | 可逆 |
| --- | --- | --- | --- | --- |
| offload | 删行 | 保留 | 不动 | restore |
| forget | 忽略 | 不动 | 变化后可重新导入 | 重新 ingest |
| delete (soft) | tombstone | tombstone | 不动 | restore |
| purge | 删行 + blob | 删副本 | 不动 | 否，需确认 |

- `delete` 撤销所有 share；子 session 保留，标为 orphan。
- `purge` 只在没有其他 session 引用该 blob 时删除；否则保留 blob。
- 所有破坏性操作写 `AuditEntry`。

### 8.5 Provider 对账

- Provider native transcript 是 native events 的 source of truth。
- 本地 archive 是 append-only shadow；上游新增事件增量导入。
- 上游删除或改写：标 `stale` / `external-deleted`，不自动删本地；由用户决定。
- 除显式 `export` 外，不向 provider 写回；不支持写回的 provider 不假装支持。
- provider subagent link 只在 provider 暴露 parent id 时建立；否则留空。

### 8.6 Redaction

- Redaction 是 overlay，不是原地修改 event。
- `share` / `export` / `sync` 按 profile 应用；archive 原文保留（除非 purge）。
- Fork 默认继承父 session 的 redaction overlay；可在 `ForkSpec` 覆盖。
- Redaction 也写 audit；被 redact 的字段在搜索结果中不可见。

## 9. 状态机

```text
captured ──► idle ──► running ──► completed
                │         │
                │         ├─► failed
                │         └─► cancelled
                ├─► paused ──► running
                ├─► forked（child session）
                ├─► shared（snapshot / live）
                ├─► archived
                ├─► offloaded（cloud-only）
                └─► deleted（soft）──► purged
```

不是每个 session 都有 live run；`idle` 表示有 archive、没有正在执行的 run。

## 10. CLI（目标）

当前 fork / resume 只在 TUI 和 MCP 暴露；下面是目标一等命令。参数名以实际实现为准。

```bash
# fork / checkpoint / rewind
sivtr fork <ref> --at end --context last:20 --attachments copy
sivtr fork <ref> --at event:42 --provider codex
sivtr checkpoint <ref> --label before-refactor
sivtr rewind <ref> --to <checkpoint>          # = fork at checkpoint，移动 head
sivtr split <ref> --at event:42

# resume / runs
sivtr resume <ref> --from end --placement local --runtime native
sivtr resume <ref> --from <checkpoint> --runtime cross-provider --side-effects dry-run
sivtr run list <ref>
sivtr run cancel <run-id>

# cloud / policy
sivtr sync policy <ref> --mode encrypted-cloud --retention 90d --attachments strip
sivtr sync policy --tag research --mode local-only
sivtr offload <ref>
sivtr restore <ref>
sivtr forget <ref>
sivtr rm <ref> --soft
sivtr trash restore <ref>
sivtr purge <ref> --yes

# share / governance
sivtr share <ref> --events 10..50 --redact secrets --ttl 7d
sivtr tag add <ref> research
sivtr audit <ref>
sivtr link <ref> --pr 123
```

MCP 对应新增/调整：

- `session_fork`：接受 `ForkSpec`，不再只有 `command`。
- `session_fork_at`：保留，作为 `fork --at event` 的简写。
- `session_resume`：接受 `ResumeSpec`，并把 updates 写回 archive。
- `session_runs` / `session_checkpoint` / `session_policy`：新增只读或管理工具。

## 11. 分阶段

### P0：地址与记录（无行为变化）

- 定义 `EventSeq` 的稳定地址和 CLI flag。
- 新增 `session_runs`、`session_checkpoints`、`session_audit`。
- 现有 `fork_at` / replay / resume 开始写 run 和 audit。
- 统一 relation 命名：`fork` = 复制前缀；`resume` = 新 run；修掉 replay 写 `resume` 的歧义。

### P1：ForkSpec / ResumeSpec

- 引入 spec 类型和 CLI。
- `resume` updates 回写 archive。
- `checkpoint` / `rewind` 的 workspace snapshot 先支持 git tree + dirty diff + untracked manifest。
- `LineageEdge` 双写，读取仍走 `parent_global_id`。

### P2：per-session cloud policy

- `SessionPolicy` + effective policy 解析。
- `offload` / `restore` / `forget` / soft delete 的统一语义。
- catalog revision 上的 version history / restore point。
- `share` 的 event range + attachment strip。

### P3：治理与合并

- redaction profile、ACL、watermark、audit UI。
- trash / undo / bulk ops。
- `merge` 先做 concat/link；语义合并另立 ADR。
- provider subagent lineage（等 provider 暴露 parent id）。

## 12. 非目标

- LLM 摘要、自动标题、任务/决策提取。智能层是独立插件，不阻塞本设计。
- 屏幕/音频录制。捕获仍以 shell、provider transcript、显式 import 为主。
- bit-exact 模型 replay。只保证 recorded tool output 可重放；模型输出不承诺确定性。
- 会话语义合并。P0-P2 只做结构性 fork / concat / link。
- 向 provider 原生 session 写回。除显式 `export` 外不修改 provider 文件。

## 13. 开放问题

1. `merge` 的最小可用语义：concat、link，还是共享一个 head？需要单独 ADR。
2. cross-provider resume 的 context 保真度：全量 transcript、压缩，还是按 token budget 裁剪？
3. provider 上游改写同一 session 时，archive 是标 stale 还是保留双版本？
4. cloud-only offload 的密钥托管：设备全部离线时如何 restore？
5. `fork_at` 默认是否复制附件 link？当前实现只复制 body，附件策略需要明确。
6. event 级 redaction 后，已 share 的 snapshot 如何披露/撤回？只能 revoke 未来访问。
7. `multi-run` 的 UI：同一 session 多条 live run 如何排序、取消、比较？
