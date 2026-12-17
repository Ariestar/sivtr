# Session Studio 实施任务

2026-12-14 · 工作清单。`[ ]` 未验收，`[~]` 部分交付，`[x]` 通过本地验证；不能把产品设计当成已上线功能。
参考 [生命周期草案](session-lifecycle.md)、[资源引用](uri.md)、[云端决策](adr/0002-cloud-teams-and-search.md)。本清单细化草案；不采用双写迁移，不做语义分析、自动摘要、模型路由或进程调度。

## 验收故事

同一份原始历史产生三个独立版本：完整云端副本、带两张图的工作分支、遮住路径的五条分享。再从另一终端引入一次测试结果。原始文件追加、重排或删除后，冻结版本不漂移。工作分支可继续，接收者不能反查被排除内容。换机能恢复已同步的版本，撤销本地编辑不能承诺收回已下载副本或撤销命令。

## 协作契约

- 模型：Session 只有一个 canonical id。Revision 固定内容，Selection 有序，View 是可命名、可移动的版本头，Run 记录实际执行。选区基于 WorkRef，不用新的 URI 语法。Event 与 captured record 位置区分，位置 1-based；固定引用还要携带来源版本，不能只记序号。
- 实现位置：`crates/sivtr-core/src/studio/`。父任务负责 `mod.rs`、`store.rs`、注册、schema 接线、CLI/MCP/daemon 接线和联合验收。其他模块各自定义有类型的输入，拒绝未知操作、非法字段和越界；共用 `anyhow::Result`。不修改依赖、不使用模型、不触碰真实 profile、不提交或发布。共享工作树只改分配的文件，父任务统一编译；子任务只格式化自己的文件。
- 主入口 `sivtr_core::studio::execute(conn: &rusqlite::Connection, request: serde_json::Value) -> anyhow::Result<serde_json::Value>`。外部 envelope 为 `{op: string, ...}`。CLI `sivtr studio` 从 JSON 文件或 stdin 读取；Web 仅允许安全操作，禁止传入命令、文件路径或外部目标。MCP 不扩大已有执行权限。
- `studio::edit` 提供 `Item { source: String, revision: String, index: u64, kind: String, value: serde_json::Value }`，均为 pub，Clone/Debug/PartialEq/Serialize/Deserialize。source = canonical id，revision = 原始快照内容哈希，kind = `event` 或 `record`，value 为原始 SessionEvent / WorkRecord 的 JSON 或派生值。`pub fn apply(items: &mut Vec<Item>, edit: Edit) -> anyhow::Result<()>`。Edit 采用 `{action: ..., ...}`。向外披露前必须另做输出投影，不能直接发送 Item。
- `studio::store` 提供 `pub fn items(conn: &Connection, revision: &str) -> Result<Vec<Item>>` 及 `pub fn capture(conn: &Connection, source: &str) -> Result<String>`，source 接受 canonical id 或 provider/native，返回 revision 哈希。`{op:"capture",source}`、`{op:"show",revision}`、`{op:"edit",revision,edits:[...]}` 返回 `{revision,items}`；可选 `name` + `expected` CAS 移动 view。`{op:"views"}` 返回 `[{name,revision}]`，`{op:"history",name}` 返回 `[{revision,...}]`；`{op:"undo"|"redo",name,expected}` 返回 `{revision,items}`。`{op:"compose",revisions:[...],name?,expected?}` 按顺序拼接。
- 其他模块只暴露 `pub fn execute(conn: &Connection, request: Value) -> Result<Value>`，request 保留外层 `op`，用带标签枚举解析。DDL 按需 `CREATE TABLE IF NOT EXISTS`，不更改共享 schema 定义。各模块记录实际请求示例、失败语义和测试结果。测试用内存库或 `%TEMP%` 下隔离 home；不用真实 provider、真实存储或公网。

## P0 · 固定历史

- [x] S01 固定 event 与 captured record 两种 body，内容寻址去重，源追加或重建不能改变旧版本。空选区合法；无效来源和缺失版本报错。
- [x] S02 可命名的视图、原子 CAS、历史记录、撤销/重做、撤销后另存分叉；历史仍可寻址。不能把用户创建的唯一副本放进可丢弃的缓存。
- [x] S03 以内容/来源区分版本差异；blame 返回原始位置；Inspector 显示使用位置、引用、来源、附件和大小。

## P1 · 选区与 P2 · 编辑（edit）

- [x] E01 全选/区间/非连续/反选；跨 session 合并，交并差按稳定位置去重，拼接保序保重复。兼容已有 WorkSet 选区，区分 turn、part 与原始事件。
- [~] E02 选择、剪切、插入、排序、拆分、拼接、前后裁剪；派生替换与按 JSON Pointer 遮蔽，不篡改原文。折叠只影响阅读；排除影响下游。
- [~] E03 书签、pin、comment、stash、保存选区、恢复和 reset。纯结构规则按角色、消息类型、工具状态、输出体积等筛选；pin 不能覆盖隐私限制。
- [~] E04 同一条目重复出现、空集、错位工具结果、缺失路径、跨来源同序号、原子失败测试。

## P3 · 分支和检查点

- [~] F01 修复现有 fork_at 附件引用；fork 原始前缀与剪辑版，保留来源谱系，不修改父历史。完整/指定位置/末尾 N/仅 pin/空白皆由选区表达。
- [~] F02 命名对话和上下文 checkpoint，按版本恢复新分支，保留原头。比较分支、定位分叉点和上游。
- [x] F03 工作区 checkpoint 记录 Git 基线、已跟踪差异和显式选择的未跟踪内容；恢复到独立目录，预览覆盖，拒绝越界路径、链接逃逸、重复写入和错误仓库。禁止自动采集环境变量。

## P4 · 续接与上下文（run）

- [x] R01 结构化上下文选择、成本估算与预算、附件清单、截断提示、纯预览。区分原生续接、从片段重建、跨 provider 重建和只读回放。
- [~] R02 显式命令和 cwd，拒绝无效 native link。运行前记录意图、并发保护、归档返回事件、关联 canonical id 和原始 revision，失败可追溯；禁止自动重跑工具。TUI X 按此前要求暂缓。
- [~] R03 retry 生成独立尝试；run 对比、超时/崩溃恢复和多设备写入冲突。真实 provider 验证单独授权。

## P5 · 资料库和云盘

- [x] L01 逻辑归档、恢复、回收站及多选操作；与卸载、忽略、永久清除明确区分，默认浏览过滤，记录可逆操作。
- [~] L02 多归属 collection、智能条件（provider、workspace、行数、同步、日期、标签）、规则的作用域与冲突解释。列表、Inspector 和搜索语义一致。
- [x] C01 按 session 选择 local-only、同步、云端、离线固定。上传、自动同步、状态、retention 和附件策略共用一个决策点；禁止隐私规则被低优先级覆盖。
- [~] C02 远程版本、按需拉取、选择性同步、恢复新分支；并发不静默覆盖，旧版本和未同步本地内容受 GC 保护；离线设备不能复活已删除对象。
- [x] C03 单个冻结版本可显式备份并恢复对应视图名、检查点、标注和精确选段。已验证名称冲突回滚和重复恢复。不能把裁剪副本当成完整灾备。
- [ ] C04 跨设备自动合并视图历史与标注变更、保留删除标志、支持版本清理及换钥。

## P6 · 附件、分享和可携带性

- [~] A01 每个引用单独 attach/detach，保存/批量下载、大小限制、hash 校验、引用反查，GC 预览和安全回收。相同内容不同位置不丢失。
- [x] A02 Portable session 离线导出、校验、导入；含选中版本、来源、附件和可选历史，支持加密，拒绝损坏、重复条目、过大输入及路径逃逸。
- [~] P01 分享和导出基于最终投影；隐藏、脱敏和加密分开，来源、cwd、标题、工具输入输出及附件逐个核对；预览与实际字节一致。不得用视图直接授权访问完整来源。
- [~] P02 固定快照、到期、撤销、访问审计、跨设备删除和清理；本地字段加密及密钥管理另做安全验收。

## P7 · 交互交付

- [x] U01 CLI/MCP 调用同一核心，结构错误返回可操作信息。保留现有引用格式，避免新增一套平行命令实现。
- [~] U02 Web Studio 从真实会话进入，展示来源、剪辑、版本历史、独立目的视图及预览；版本冲突不覆盖草稿，支持键盘和窄屏。
- [~] U03 TUI 导航/多选复用现有 WorkSet，支持保存、裁剪与分支；保持 X 原行为。
- [~] U04 检验跨入口 round trip，空状态、超限、离线、权限拒绝、冲突和跨平台路径；构建、fmt、严格 clippy、workspace 测试、Web 类型和构建检查。

## 使用入口

- Web：资料库 → 一条会话 → **Studio**。Branch / Cloud / Share 是独立的本地草稿。保存视图不会上传、不会启动 agent。创建本地分支需确认。Cloud 选段上传和正式发布仅由可信 CLI 发起。
- TUI：`S` 存为命名版本、`B` 保存并分支、`[` / `]` 裁掉焦点轮次之前 / 之后的已选行。`X` 原样保留。远程挂载只读。
- CLI：`sivtr studio capture claude/<native-id> --name experiment`、`sivtr studio views`、`sivtr studio history experiment`、`sivtr studio show <revision>`、`sivtr studio fork <revision>`。`sivtr studio --file request.json` 或标准输入接受单个 JSON 对象。请求文件可以触发真实文件写入、进程或上传，只能使用可信输入。
- MCP：`sivtr_studio` 接收 `{"request":{"op":"views"}}`。只允许本地编辑、分支、检查和预览，不执行命令或发布。Web 和 daemon 要同时更新到协议 7。

### 一条完整的工作流

每行是独立请求。用第一次 capture 返回的 revision 替换 `R0`；用 edit 的结果替换 `R1`。`expected` 是写入前观察到的同名视图头，不是要写入的新值。不要把示例中的序号套到未检查的记录上。

```jsonl
{"op":"capture","source":"claude/demo","name":"experiment"}
{"op":"checkpoint","name":"before-cut","revision":"R0"}
{"op":"edit","name":"experiment","expected":"R0","revision":"R0","edits":[{"action":"keep","indices":[1,3]},{"action":"mask","index":1,"path":"/text"}]}
{"op":"diff","left":"R0","right":"R1"}
{"op":"inspect","revision":"R1"}
{"op":"context","revision":"R1","runtime":"rebuild","budget_tokens":8000}
{"op":"disclose","revision":"R1","include_attachments":false,"export":true}
{"op":"fork","revision":"R1"}
{"op":"undo","name":"experiment","expected":"R1"}
{"op":"restore","checkpoint":"before-cut","name":"another-view"}
```

### 操作索引和安全边界

| 工作 | 请求与约束 |
| --- | --- |
| 选段 | `selection.refs` 接收 `session/<canonical-id>/1/p1` 等本地 WorkRef。`edit.edits` 依次执行 keep、exclude、order、mask、replace、trim、filter；序号是**当前**顺序，JSON Pointer 的数组下标从 0 起。 |
| 组合 | `compose.revisions` 保留顺序和重复；`set.left/right/operation` 支持 union、intersect、difference。`insert` 从 `from` 版本插入到 `at`，`split` 返回 left/right 版本。stash 使用命名选段，reset 用 show 更新版本头。 |
| 标注 | `mark` 要求 revision、index、kind（pin/bookmark/comment/fold），提供 label 添加或覆盖，省略则移除。`marks` 列出，`pinned` 生成新选段。标注属于具体版本，不自动传播。 |
| 分支 | Studio fork 创建独立的本地归档，不启动 agent。captured record 作为引用文本，原始事件保持结构。仅一个来源时有直接父节点；组合来源通过 inspect 反查。新分支与续接产物默认 local-only。 |
| 工作区 | `workspace_capture` 提供 repo 和显式 untracked 清单；`workspace_show/list/restore` 查询和还原。restore 默认预览，apply 只写独立空目录，结果是文件树，不是带 .git 的 worktree。 |
| 续接 | `context/replay` 不启动进程；`continue/retry` 运行需显式 apply、consent、绝对 cwd、command 数组、prompt。`runs` 按 session 查看；`run_diff` 比较 a/b。估算不是 provider 计费真值。避免在命令参数中放凭证。 |
| 资料库 | `library_archive/trash/restore` 接收 sessions 数组；`library_history/undo` 操作审计 id；`library_list.state` 支持 active、archived、trashed、all。`collection_create/update/delete/list/add/remove/members/explain/for_session` 组织与检查归属；规则仅按结构匹配。 |
| 云盘 | `drive_policy_set` 指定 session、expected（新建用 0）和 policy。sync 可用 local-only 或 encrypted-cloud；placement 可用 pinned/keep/evictable；attachments 可用 include/strip。`drive_status/push/pull/retention/offload/restore/versions/restore_version/gc`。冲突不覆盖；自动同步遵守 auto_sync。已有副本切换 local-only 不会自动删云端数据。 |
| 冻结副本 | `replica_push` 提供 revisions，默认计划、confirm 才上传；`replica_list/status/pull` 查询和拉取。只复制冻结内容；不是全库备份。版本历史需显式 versioning=true。**存在远端历史或 replica 时拒绝 rekey**，避免丢失解密能力。 |
| 附件 | `attachment_attach` 提供 revision、media_type、base64 data，`attachment_detach` 使用来源 index，歧义时指定 source。`attachment_list/read/refs/verify` 检查与读取，`attachment_gc` 默认只列超过 24 小时的孤立负载，apply 才回收。 |
| 便携与隐私 | `portable_export/verify/import` 交换 base64 包，可选 history；`field_hide/encrypt/decrypt` 提供 revision、fields（index/path）。密钥为 32 字节原始密钥的 hex 表示，不是口令。加密仅保护选定派生内容，原文和旧版仍在本机。 |
| 披露 | `disclose` 的 export=true 查看记录投影；`share_snapshot` 无 confirm 只预览，发布需要 confirm 和匹配的 preview digest。自动脱敏不识别所有私人信息，图片内容需人工检查。已下载副本不能追回。 |

### 换机恢复：内容与标注分开授权

`replica_push` 不带私人备注。需要同时保留视图名、检查点和标注时用下面的独立操作。按顺序分别在两台配置了同一远端与库密钥的设备上运行，先检查计划中所有名称和评论。`R1`、`SNAPSHOT` 替换为真实哈希。

```jsonl
{"op":"replica_snapshot","revision":"R1"}
{"op":"replica_snapshot","revision":"R1","confirm":true}
```

```jsonl
{"op":"replica_snapshots"}
{"op":"replica_restore","snapshot":"SNAPSHOT"}
{"op":"replica_restore","snapshot":"SNAPSHOT","prefix":"laptop/","apply":true}
```

- 预览不写远端；恢复预览也不导入内容。快照只含**当前指向该版本**的视图名和检查点，以及该版本的标注。不会上传历史分支、其他修订、工作区文件或运行日志。相同内容可以有多个不可变的标注快照。
- 目标上已有同名但指向不同内容的视图或检查点，整批元数据回滚。可换名前缀重试。标注按版本归属，不能以前缀消除标注冲突。完全相同的导入是幂等的。冲突时已下载的不可变内容可保留在本地。
- 文件和 S3 传输使用配置的库密钥加密。持有库密钥的一方能解密，不承诺零知识。个人快照和公开分享是两条不同路径。

## 尚未验收与实现边界

- E02–E04：fold 标记还不是完整的折叠阅读器。任意组合不保证工具输入输出配对；不会模拟执行。过滤、替换和选区有测试，未对所有 provider 验证上下文保真度。
- F01–F02：剪辑分支与 checkpoint 可用；旧 MCP fork_at 和 ACP fork 未全面统一。尚无完整多父分支树浏览与公共祖先计算。工作区只是独立恢复，不自动切换仓库。
- R02–R03：本机有运行记录、失败、重试和过期租约回收；未实现跨设备运行锁或可靠的 ACP 超时终止。真实 agent 的 native load 仍需单独验证。
- L02、C02–C03：智能集合不是动态云策略；未做标签/工作区策略继承、整套命名视图/标注/检查点跨机自动复制、旧版本换钥及生命周期清除。资料库分组和归档状态仍在本机 archive。远端版本和冲突用临时后端验证，未验证真实 S3、多设备离线交错和所有删除路径。
- A01、P01–P02：附件读取返回 base64，不直接批量写目录。分享不支持的事件要先显式排除。未做真实外发、接收端访问审计、跨设备彻底清除和密钥托管。`local-only` 是复制规则，不等同禁止用户主动导出。
- U02–U04：生产 Web 构建、CLI/stdio MCP 跨进程测试与 TUI 选区单测可重复；未完成真实浏览器、daemon、TUI 端到端联测及 macOS/Linux 矩阵。

## 发布门槛

1. 仅有类型、计划、模拟 UI 或未接线 helper 不算交付；需能从真实入口操作并有可重复验证。
2. 无损编辑验证父历史字节不变；版本保存验证重启、源变化、CAS、撤销后再编辑。导出验证被排除字段与附件在负载中均不存在。
3. 云端、原生启动、删除以及 workspace 恢复只用临时夹具，禁用真实账户和真实资料。发布、推送、生产环境验证不包含在本任务中。
