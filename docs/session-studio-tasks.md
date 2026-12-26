# Session Studio 实施任务

> **Superseded by the Thread model (2026-12-19).** See [thread-model.md](thread-model.md)
> and [thread-prd.md](thread-prd.md). The old `sivtr studio` CLI, MCP
> `sivtr_studio`, daemon `Studio`/`StudioCloud` requests, session web endpoints,
> and session/Studio compatibility adapters described below were removed. This
> file is a historical design record only; `thread_migrate` handles one-way
> migration of existing Studio data.

2026-12-18 · 工作清单。2026-12-19 起：旧 Next.js `web/` 已移除，由 `desktop/` 的原生 Native Shell（NSH 0.10.1，TSX + Rust 扩展）桌面控制台取代；下文历史记录中的 “Web” 指旧网页端，当前客户端路径、UI 与测试以 `desktop/` 为准；daemon 的旧 `LocalRequest::Web*` / `WebJson` 兼容名已改为 `Config*` / `SystemInfo` / `Storage*` / `CloudStatus` / `Credentials*` / `Json`，协议版本 10。`[ ]` 未验收，`[~]` 部分交付，`[x]` 通过本地验证；不能把产品设计当成已上线功能。
参考 [生命周期草案](session-lifecycle.md)、[资源引用](uri.md)、[云端决策](adr/0002-cloud-teams-and-search.md)。本清单细化草案；不采用双写迁移，不做语义分析、自动摘要、模型路由或进程调度。

## 验收故事

同一份原始历史产生三个独立版本：完整云端副本、带两张图的工作分支、遮住路径的五条分享。再从另一终端引入一次测试结果。原始文件追加、重排或删除后，冻结版本不漂移。工作分支可继续，接收者不能反查被排除内容。换机能恢复已同步的版本，撤销本地编辑不能承诺收回已下载副本或撤销命令。

## 协作契约

- 模型：Session 只有一个 canonical id。Revision 固定内容，Selection 有序，View 是可命名、可移动的版本头，Run 记录实际执行。选区基于 WorkRef，不用新的 URI 语法。Event 与 captured record 位置区分，位置 1-based；固定引用还要携带来源版本，不能只记序号。
- 实现位置：`crates/sivtr-core/src/studio/`。父任务负责 `mod.rs`、`store.rs`、注册、schema 接线、CLI/MCP/daemon 接线和联合验收。其他模块各自定义有类型的输入，拒绝未知操作、非法字段和越界；共用 `anyhow::Result`。不修改依赖、不使用模型、不触碰真实 profile、不提交或发布。共享工作树只改分配的文件，父任务统一编译；子任务只格式化自己的文件。
- 主入口 `sivtr_core::studio::execute(conn: &rusqlite::Connection, request: serde_json::Value) -> anyhow::Result<serde_json::Value>`。外部 envelope 为 `{op: string, ...}`。CLI `sivtr studio` 从 JSON 文件或 stdin 读取；桌面端经 daemon `LocalRequest::Studio` 走固定操作/字段 allowlist，云操作另走 `LocalRequest::StudioCloud` 本机云桥，禁止传入命令、任意文件路径、远程地址或凭证。MCP 不扩大已有执行权限。桌面端、daemon 与远程 wire 协议为 8；`Studio`/`StudioCloud` 仅本机控制通道。
- `studio::edit` 提供 `Item { source: String, revision: String, index: u64, kind: String, value: serde_json::Value }`，均为 pub，Clone/Debug/PartialEq/Serialize/Deserialize。source = canonical id，revision = 原始快照内容哈希，kind = `event` 或 `record`，value 为原始 SessionEvent / WorkRecord 的 JSON 或派生值。`pub fn apply(items: &mut Vec<Item>, edit: Edit) -> anyhow::Result<()>`。Edit 采用 `{action: ..., ...}`。向外披露前必须另做输出投影，不能直接发送 Item。
- `studio::store` 提供 `pub fn items(conn: &Connection, revision: &str) -> Result<Vec<Item>>` 及 `pub fn capture(conn: &Connection, source: &str) -> Result<String>`，source 接受 canonical id 或 provider/native，返回 revision 哈希。`{op:"capture",source}`、`{op:"show",revision}`、`{op:"edit",revision,edits:[...]}` 返回 `{revision,items}`；可选 `name` + `expected` CAS 移动 view。`{op:"views"}` 返回 `[{name,revision}]`，`{op:"history",name}` 返回 `[{revision,...}]`；`{op:"undo"|"redo",name,expected}` 返回 `{revision,items}`。`{op:"compose",revisions:[...],name?,expected?}` 按顺序拼接。
- 其他模块只暴露 `pub fn execute(conn: &Connection, request: Value) -> Result<Value>`，request 保留外层 `op`，用带标签枚举解析。DDL 按需 `CREATE TABLE IF NOT EXISTS`，不更改共享 schema 定义。各模块记录实际请求示例、失败语义和测试结果。测试用内存库或 `%TEMP%` 下隔离 home；不用真实 provider、真实存储或公网。

## P0 · 固定历史

- [x] S01 固定 event 与 captured record 两种 body，内容寻址去重，源追加或重建不能改变旧版本。空选区合法；无效来源和缺失版本报错。
- [x] S02 可命名的视图、原子 CAS、历史记录、撤销/重做、撤销后另存分叉；历史仍可寻址。不能把用户创建的唯一副本放进可丢弃的缓存。
- [x] S03 以内容/来源区分版本差异；`inspect` 返回每项来源 revision/原始序号、引用（view/checkpoint/branch）、体积/顶层附件 hash 与 marks；桌面端 Inspector 展示字段、origin revision、value size 与字段操作，附件面板显示附件与引用。

## P1 · 选区与 P2 · 编辑（edit）

- [x] E01 全选/区间/非连续/反选；跨 session 合并，交并差按稳定位置去重，拼接保序保重复。兼容已有 WorkSet 选区，区分 turn、part 与原始事件。
- [~] E02 选择、剪切、插入、排序、拆分、拼接、前后裁剪；派生替换与按 JSON Pointer 遮蔽，不篡改原文。桌面端折叠阅读只影响阅读（可本地展开/收起，保留 fold 标记）；排除影响下游。过滤、替换、选区有核心/编辑器测试，未对所有 provider 验证上下文保真度。
- [~] E03 书签、pin、comment、fold 标记，内部剪贴板（复制/剪切/粘贴引用），保存选区/命名视图、restore 与 reset。纯结构规则按角色、消息类型、工具状态、输出体积等筛选；pin 不能覆盖隐私限制。尚无独立持久化 stash 操作。
- [~] E04 同一条目重复出现、空集、错位工具结果、缺失路径、跨来源同序号、原子失败测试。

## P3 · 分支和检查点

- [~] F01 修复 fork_at 附件引用并为新分支预留 local-only（MCP fork_at 测试已验证附件、谱系和 local-only）；Studio fork 原始前缀与剪辑版，保留来源谱系，不修改父历史。完整/指定位置/末尾 N/仅 pin/空白皆由选区/编辑表达；旧 MCP fork_at 与 ACP fork 尚未统一到 Studio 谱系。
- [x] F02 命名对话、上下文 checkpoint 与按版本恢复新分支，保留原头；`branch_graph`/`branch_compare` 输出多父 DAG、分叉点、公共祖先和上游；`branch_merge` 支持选段合并、预览、命名头 CAS 和多父谱系。核心、桌面端本地路由、真实 daemon 集成测试与早先直接 Studio 浏览器的分支预览/合并已通过。
- [x] F03 工作区 checkpoint 记录 Git 基线、已跟踪差异和显式选择的未跟踪内容；恢复到独立目录，预览覆盖，拒绝越界路径、链接逃逸、重复写入和错误仓库。禁止自动采集环境变量。

## P4 · 续接与上下文（run）

- [x] R01 结构化上下文选择、成本估算与预算、附件清单、截断提示、纯预览。区分原生续接、从片段重建、跨 provider 重建和只读回放。
- [~] R02 显式命令和 cwd，拒绝无效 native link。运行前记录意图、并发保护、归档返回事件、关联 canonical id 和原始 revision，失败可追溯；禁止自动重跑工具。Resume/X（ACP 续接）暂缓，此前实现记录保留。
- [~] R03 retry 生成独立尝试；run 对比、超时/崩溃恢复和多设备写入冲突。真实 provider 验证单独授权。

## P5 · 资料库和云盘

- [x] L01 逻辑归档、恢复、回收站及多选操作；与卸载、忽略、永久清除明确区分，默认浏览过滤，记录可逆操作。
- [~] L02 多归属 collection、结构化规则（provider、workspace、行数、同步、日期、标签）与作用域冲突解释已在核心/CLI 实现并测试；桌面端仅开放 `collection_list`。列表、Inspector 和搜索语义统一尚未完全验收。
- [x] C01 按 session 选择 local-only、同步、云端、离线固定。上传、自动同步（daemon 捕获循环按配置 `cloud_push`/`cloud_pull` 与 per-session `auto_sync`/local-only 执行）、状态、retention 和附件策略共用一个决策点；禁止隐私规则被低优先级覆盖。
- [~] C02 远程版本、按需/选择性拉取、恢复 local-only 新分支；并发不静默覆盖，旧版本和未同步本地内容受 GC 保护；删除 tombstone 防止离线设备复活。临时文件后端测试通过，未验证真实 S3/多设备离线交错。
- [x] C03 单个冻结版本可显式备份并恢复对应视图名、检查点、标注和精确选段。已验证名称冲突回滚和重复恢复。不能把裁剪副本当成完整灾备。
- [~] C04 组织同步默认关闭（opt-in），跨设备合并视图历史、检查点、标注与资料库组织，保留删除 tombstone 并保留冲突候选；版本清理与换钥已实现并通过临时文件/故障注入后端测试（活动共享拒绝、租约超时安全停、日志恢复）。真实 S3、多设备离线交错与部署未验。

## P6 · 附件、分享和可携带性

- [~] A01 每个引用单独 attach/detach，保存/批量下载、大小限制、hash 校验、引用反查，GC 预览和安全回收。桌面端支持单文件 attach/detach、校验、引用与分批下载（单文件 16 MiB，批次 16 项/16 MiB，总下载 48 MiB/64 项，不内联 HTML/SVG）；相同内容不同位置不丢失。
- [x] A02 Portable session 离线导出、校验、导入；含选中版本、来源、附件和可选历史，支持加密，拒绝损坏、重复条目、过大输入及路径逃逸。
- [~] P01 分享和导出基于最终投影（`disclose` 与 `share_snapshot` 共用 selection/digest）；隐藏、脱敏和加密分开，来源、cwd、标题、工具输入输出及附件逐个核对；预览与实际字节一致。不得用视图直接授权访问完整来源。桌面端只预览并交接可信 CLI，真实外发未验证。
- [~] P02 固定快照、到期、撤销、本机控制审计、字段隐藏/加密/解密；服务端接收端访问审计需要新 Worker 的 `/api/shares/<id>/audit`（旧 Worker 返回 404 报不可用）；跨设备彻底清除、密钥托管和真实外发未验。

## P7 · 交互交付

- [x] U01 CLI/MCP 调用同一核心，结构错误返回可操作信息。保留现有引用格式，避免新增一套平行命令实现。
- [~] U02 桌面端（NSH，`desktop/`）Studio 从资料库进入真实会话：并排/双会话编辑、组合、内部剪贴板、选段编辑、折叠阅读、标注、diff、版本/历史/检查点、字段与附件、分支图/比较/选段合并预览（过期预览拒绝；命名头移动独立 CAS）、本机云桥、分享预览到可信 CLI 交接。已迁移到 Native Shell（NSH 0.10.1）并以 `desktop/` 的 `nsh test` 覆盖六屏、Studio 工作台与云面板（fake backend + 移植域测试）；旧 `web/` 的隔离浏览器端到端复测作为历史记录保留（仅合成数据，见验证记录）；全部面板逐项手工点击、真实 daemon 下的 NSH 窗口逐项验收、正确密钥的浏览器解密、附件 detach/下载未验。
- [~] U03 TUI 导航/多选复用现有 WorkSet，支持保存、裁剪与本地分支；`V` 版本覆盖层支持 views/history/checkpoints、`c` 检查点、`b` Fork、`R` 恢复、`u`/`r`、`d` diff；远程挂载只读；早先 ConPTY `V` 和 `c` 成功，最新 ConPTY 复测 `V` 列出视图、Enter 读取、`c` 检查点、Esc+`q` 与单独 Ctrl+C 均 exit 0 且 stderr 0 字节（无 "Pick cancelled"）；TUI 主会话列表加载未验；Resume/X 暂缓。
- [~] U04 跨入口 round trip、空状态、超限、离线、权限拒绝、冲突和跨平台路径；历史记录：Windows GNU workspace 1370 pass/2 ignored，strict clippy（all features）、fmt、build，旧 Web 146 pass（真实 CLI+daemon+route+stdio MCP）、tsc/build/tokens，Worker 16 pass；2026-12-19 迁移后桌面端（NSH）`nsh test` 200 pass、`nsh check`、`nsh build` 通过，Worker 16 pass；未验证当前 Linux/macOS CI、真实 S3/真实外发、部署或发布。

## 使用入口

- 桌面端（NSH）：`desktop/` 原生 TSX + Rust 扩展应用（NSH 0.10.1；Windows 用 `scoop install nsh`；命令 `nsh check`/`nsh test`/`nsh build`/`nsh run`/`nsh package`），连接本地 daemon 协议 8；打包应用按 `SIVTR_BIN` → 同目录 → 仓库 `target/debug|release` 祖先 → `PATH` 查找 `sivtr` CLI。资料库（Library）→ 一条会话（Session）→ **Studio**。编辑器支持并排会话/双会话、组合草稿、内部剪贴板、选段编辑（keep/exclude/order/mask/replace）、折叠阅读、标注、diff、命名视图/历史/检查点、字段隐藏/加密/解密、附件 attach/detach/校验/引用/分批下载。Branch / Cloud / Share 是独立草稿；保存命名头不覆盖其他视图、不启动 agent，创建本地分支需确认。Branch 面板提供分支图、比较与选段合并：合并必须先预览，apply 携带 `preview_revision` 且路由重跑预览拒绝过期；桌面端合并禁止 `name`/`expected`，移动命名头走独立 `show`/`edit` 等 `expected` CAS。Cloud 面板只经本机 `/api/studio/cloud` 云桥；Share 面板只做 `disclose` 预览并交接可信 CLI，桌面端不上传、不建链接。
- TUI：`S` 存为命名版本、`B` 保存并分支、`V` 打开 Studio Versions 覆盖层（views/history/checkpoints）。覆盖层内 `Enter` 打开 revision/WorkRef、`d` 预览与当前选择的差异、`R` 按 CAS 恢复为命名视图、`c` 新建检查点、`u`/`r` 撤销/重做视图头、`b` 将所选 revision Fork 为本地归档分支（不启动 provider、默认 local-only）、`S`/`B` 回选择器保存/分支、`q`/Esc 关闭；`[` / `]` 裁掉焦点轮次之前 / 之后的已选行。远程挂载只读。既有 ACP `F`/`X` 入口保留在代码中；本轮 Resume/X 暂缓（此前实现记录保留）。
- CLI：`sivtr studio capture claude/<native-id> --name experiment`、`sivtr studio views`、`sivtr studio history experiment`、`sivtr studio show <revision>`、`sivtr studio fork <revision>`。`sivtr studio --file request.json` 或标准输入接受单个 JSON 对象；`drive_*`/`replica_*` 经 `studio_replica` 适配器（策略读写可无云运行，其余需已配置云），`share_snapshot` 走固定快照路径。分享交接：`sivtr studio share_snapshot <revision> --confirm --preview <digest> --expires 7d [--no-attachments]`。清理/换钥：`sivtr sync prune --session <ref> --version <hash> [--apply --preview <digest>]`、`sivtr sync rekey --yes`、`sivtr sync gc`。请求文件可以触发真实文件写入、进程或上传，只能使用可信输入。
- MCP：`sivtr_studio` 接收 `{"request":{"op":"views"}}`。允许 capture/show/selection/compose/edit/views/history/undo/redo/inspect/diff/checkpoints/checkpoint/mark/marks/pinned/restore/fork/disclose/context/library_list/collection_list/branch_graph/branch_compare/branch_merge 与 branch_workspace 的 link/unlink/list；不执行命令、不发布、不联网、不读写任意文件/工作区、不触碰字段密钥、附件负载、资料库写或云操作。桌面端、daemon 与远程 wire 协议为 8；`Studio`/`StudioCloud` 仅本机控制通道，MCP 直接走同一核心的 `studio::interactive` allowlist。

### 一条完整的工作流

每行是独立请求。用第一次 capture 返回的 revision 替换 `R0`；用 edit 的结果替换 `R1`。`expected` 是写入前观察到的同名视图头，不是要写入的新值。示例按 event 的 `/text` 字段；terminal/record 需先 `inspect` 实际 JSON Pointer，不要把示例序号或路径套到未检查的记录上。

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

### 工作区/标签云策略继承与解释

只能通过可信 CLI `sivtr studio --file request.json`（或 stdin 单个 JSON 对象）配置作用域规则。规则复用 `studio_drive_policies` 相同的字段，预览默认不写，`apply:true` 需要预览返回的 `digest` 和 `expected` CAS；状态变化（标签增删、工作区/cwd、显式策略或其他规则改动）会使旧预览报 stale。

```jsonl
{"op":"drive_policy_rule_set","scope":"workspace","subject":"/repo/app","expected":0,"policy":{"sync":"local-only"}}
{"op":"drive_policy_rule_set","scope":"workspace","subject":"/repo/app","expected":0,"policy":{"sync":"local-only"},"apply":true,"preview":"<digest>"}
{"op":"drive_policy_rule_set","scope":"tag","subject":"work","expected":0,"policy":{"placement":"keep","retention":"days:30"},"apply":false}
{"op":"drive_policy_rules","scope":"tag"}
{"op":"drive_policy","session":"terminal/demo"}
{"op":"drive_policy_rule_delete","scope":"tag","subject":"work","expected":1}
```

- 解释：`drive_policy` 返回的 `policy.explanation` 含 `priority`（`session` > `tag` > `workspace` > `account` > `default`）、`matched` 层（含 revision 与字段）、每字段 `fields[field].source`/`note`，以及 `conflicts`（winner、overridden、resolution）。同层多个 tag/workspace 规则按规范化 subject 字典序决定，全部冲突都会列出。
- 身份：tag 沿用 `normalize_tag`（去 `#`、小写、trim），在每次决策时实时读取 `session_tags`；workspace 沿用既有 workspace/cwd 规范化后精确匹配（共享 repo identity，不做前缀或子目录通配）。空 subject、空过滤和空 policy 直接拒绝，不当作全匹配。
- 隐私底线：`local-only`（显式、分支 local-only 预留、或继承）、`attachments: strip`（含账户级 strip）和 `retention: forever` 为单向底线，任何更高优先级层或规则都不能放宽；冲突在 `conflicts` 中说明。规则不能把分支或 local-only session 变成可上传，也不能绕过全局 strip 或永久留存保护。
- 预览影响：`impact` 报告匹配/变更 session 数、逐条 `before`/`after`/`changes`、`newly_uploadable` 与 `newly_auto_upload`（用于发现关闭 local-only/auto_sync-off 后的影响），以及 `conflicts`。规则写入不打开云后端、不自动上传；真正的上传仍由守护进程自动同步或显式 `drive_push`/同步入口按有效策略执行。
- 作用域：单个 session 的显式设置仍由 `drive_policy_set` 管理（保持既有立即 CAS 行为）；`drive_policy_rule_*` 拒绝 `scope:"session"` 并提示使用 `drive_policy_set`，避免重复存储入口。解释中 session 层按 canonical id 列在最高优先级。
- 权限：`drive_policy_rules`/`drive_policy_rule_*` 仅可信 CLI `sivtr studio` 通道可用；桌面端云桥 allowlist 不加入这些操作，MCP/交互入口权限不变。测试覆盖动态标签与 workspace 边界、空过滤、规则冲突、local-only/附件/forever、过期预览、CAS、真实隔离 file 后端自动/手动 push/status/retention/offload/prune 与组织同步/冻结副本保护。

### 操作索引和安全边界

| 工作 | 请求与约束 |
| --- | --- |
| 选段 | `selection.refs` 接收 `session/<canonical-id>/1/p1` 等本地 WorkRef。`edit.edits` 依次执行 keep、exclude、order、mask、replace、trim、filter（桌面端路由仅允许前五类；insert/trim/filter 与 selection/set/insert/split 走可信 CLI JSON）；序号是**当前**顺序，JSON Pointer 的数组下标从 0 起。 |
| 组合 | `compose.revisions` 保留顺序和重复；`set.left/right/operation` 支持 union、intersect、difference（CLI）。`insert` 从 `from` 版本插入到 `at`，`split` 返回 left/right 版本。无独立 stash 操作：桌面端用内部剪贴板，选段/命名版本承担保存与恢复；reset 用 show/restore 更新版本头。 |
| 标注 | `mark` 要求 revision、index、kind（pin/bookmark/comment/fold），提供 label 添加或覆盖，省略则移除。`marks` 列出，`pinned` 生成新选段；桌面端折叠阅读读取 fold 标记并支持本地展开。标注属于具体版本，不自动传播（组织同步 opt-in 时才跨设备合并）。 |
| 分支 | `branch_graph`（多父 DAG/聚焦连通分量）、`branch_compare`（关系、分叉点、公共祖先、上游、来源修改、diff）、`branch_merge`（按来源 revision/位置选段合入 base，生成新冻结 revision 与多父谱系；桌面端必须 `preview:true` 后携带 `preview_revision` apply，路由重跑预览拒绝过期，且禁止 `name`/`expected`；移动命名头是独立的 `show`/`edit` 等 `expected` CAS）。Studio fork 创建独立本地归档、不启动 agent：captured record 作为引用文本，原始事件保持结构；仅一个来源时有直接父节点，组合来源通过 inspect 反查。新分支与续接产物默认 local-only。 |
| 工作区 | `workspace_capture` 提供 repo 和显式 untracked 清单；`workspace_show/list/restore` 查询和还原。restore 默认预览，apply 只写独立空目录，结果是文件树，不是带 .git 的 worktree。桌面端分支面板只开放 `branch_workspace` 的 link/unlink/list（不暴露仓库路径、不开放 restore）。 |
| 续接 | `context/replay` 不启动进程；`continue/retry` 运行需显式 apply、consent、绝对 cwd、command 数组、prompt。`runs` 按 session 查看；`run_diff` 比较 a/b。桌面端路由只允许 `context`（强制 runtime=rebuild）预览；MCP 只读 `context`；Resume/X 暂缓（既有实现记录保留）。估算不是 provider 计费真值。避免在命令参数中放凭证。 |
| 资料库 | `library_archive/trash/restore` 接收 sessions 数组；`library_history/undo` 操作审计 id；`library_list.state` 支持 active、archived、trashed、all。`collection_create/update/delete/list/add/remove/members/explain/for_session` 组织与检查归属；规则仅按结构匹配。桌面端仅开放 `library_list`、`library_restore` 与 `collection_list`。 |
| 云盘 | `drive_policy_set` 指定 session、expected（新建用 0）和 policy。sync 可用 local-only 或 encrypted-cloud；placement 可用 pinned/keep/evictable；attachments 可用 include/strip。`drive_policy_rules`、`drive_policy_rule_set`、`drive_policy_rule_delete` 配置 workspace/tag 作用域规则（仅可信 CLI；默认先预览影响 `apply:false`，`apply:true` 必须携带预览 `digest` 并匹配规则 `expected` CAS）。session 显式设置仍用 `drive_policy_set`（立即 CAS）；解释由 `drive_policy` 的 `policy.explanation` 返回。`drive_status/push/pull/retention/offload/restore/versions/restore_version/gc/prune_versions` 与 `sivtr sync prune`。冲突不覆盖；自动同步遵守 auto_sync；已有副本切换 local-only 不会自动删云端数据。桌面端本机云桥仅开放 `drive_policy(_set/_policies)`、`drive_status`、`drive_pull`（必须显式 sessions）、`drive_versions`、`drive_restore_version`、`replica_status/list/push/pull`、`replica_org_*`，每次写操作显式 `confirm:true` 并复核预览/CAS；`drive_push`、retention/offload/gc/prune、快照、规则写入和分享发布仍只走可信 CLI。 |
| 冻结副本 | `replica_push` 提供 revisions，默认计划、confirm 才上传（桌面端云桥确认会重读后端计划并拒绝过期）；`replica_list/status/pull` 查询和拉取。只复制冻结内容；不是全库备份。版本历史需显式 versioning=true。换钥/恢复边界见下。 |
| 附件 | `attachment_attach` 提供 revision、media_type、base64 data（桌面端另可带 name/expected_hash/source），`attachment_detach` 使用来源 index，歧义时指定 source。`attachment_list/read/refs/verify` 检查与读取，`attachment_gc` 默认只列超过 24 小时的孤立负载，apply 才回收。Web 单文件 16 MiB、批次 16 项/16 MiB、下载总计 48 MiB/64 项，下载按 `application/octet-stream` 保存，不内联渲染 HTML/SVG；`attachment_gc` 不在 Web allowlist。 |
| 便携与隐私 | `portable_export/verify/import` 交换 base64 包，可选 history；`field_hide/encrypt/decrypt` 提供 revision、fields（index/path）。密钥为 32 字节原始密钥的 hex 表示，不是口令。加密仅保护选定派生内容，原文和旧版仍在本机。 |
| 披露 | `disclose` 的 export=true 查看记录投影（桌面端 Share 面板只做此预览）；`share_snapshot` 无 confirm 只预览，发布需要 confirm 和匹配的 preview digest；桌面端在确认 revision+digest+附件选项+有效期后只生成 `sivtr studio share_snapshot ... --confirm --preview ...` 命令交给可信 CLI。自动脱敏不识别所有私人信息，图片内容需人工检查。已下载副本不能追回；服务端接收端审计需新 Worker（见下）。 |

### 版本清理、换钥与审计边界

- 版本清理：`drive_prune_versions` / `sivtr sync prune` 默认只读预览；apply 需显式版本 selector（至少一个）、取云锁、重算预览并要求匹配 `preview` digest。保护当前 catalog 头、固定/永久留存、活动共享 pin、未同步本地内容/不完整附件引用；冻结副本、元数据快照、组织同步文档与删除 tombstone 不在候选；孤儿对象仅在无引用且超过 grace（默认 24 小时）时回收，已发布版本不可读时中止。仅临时文件/故障注入后端验证。
- 换钥：`sivtr sync rekey --yes` 全量预检并重写 catalog、chunks/attachments、版本历史、冻结副本、元数据快照、组织同步文档；存在 `caps/`/`pins/` 活动共享引用先拒绝（需先 revoke），损坏/未知对象及不能满足独占条件写、一致列举、回读和删除的后端也拒绝。使用 `_sivtr/rekey/` 暂存与恢复日志，崩溃可完成/回滚；新密钥经 `.key.next` 安装、旧密钥保留为 `.key.bak`。云锁租约为 30 分钟，`ensure_held` 在远端写入/提交前复核；锁丢失、换主或租约超时时安全停止写入，由重试恢复。成功后旧作用域块由 `sivtr sync gc` 回收。仅在临时/故障注入后端验证，未验证真实 S3 或生产后端。
- 审计：`sivtr audit` 只读本机 `cloud-audit.jsonl`（`origin=local`）；`sivtr share audit <id>` 额外请求托管服务 `/api/shares/<id>/audit` 的接收端访问事件，需要部署包含该路由的新 Worker。旧 Worker 或缺失分享返回 404 时明确报不可用，不编造服务端记录。Worker 代码 16 项单测通过，但未部署、未真实外发验证。

### 组织同步（opt-in）

默认关闭；`replica_org_enable` 先预览，`confirm:true` 才保存本地 opt-in（`include_comments` 默认 false）。启用后云 push/pull 及 daemon 捕获同步挂接 `org_auto_sync`/`org_auto_pull`，并可用 `replica_org_preview/status/push/pull`；`push`/`pull` 无 `confirm:true` 仅返回计划。同步命名视图时间线、检查点、标注（pin/bookmark/fold，及显式 opt-in 的 comment）、资料库 archive/trash 状态、collection/规则/显式成员；引用的 revision 仅按有效 drive policy 通过加密 replica 复制，local-only 或附件 strip 的条目列入 `blocked`，私有 comment 未 opt-in 时 withhold。冲突以每设备不可变 op log + 版本向量 + 单调时钟合并（`replica/org/v1/<opaque>.enc`，库密钥加密并绑定对象 id）：并发修改保留双方候选，删除 tombstone 胜过陈旧/离线 set；`replica_org_resolve` 用真实候选 `choose` 或 `delete`/`set` 解决，桌面端云桥只允许真实候选或 collection 名称冲突的改名/删除并重新校验预览。仅临时后端验证，未做真实 S3/多设备离线交错验收。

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

- E02–E04：桌面端折叠阅读已实现（本地展开/收起，不改选段或预览）；tool call/result 配对仅按匹配 `call_id` 显示提示，不保证任意组合配对正确；不会模拟执行。过滤、替换、选区有测试，未对所有 provider 验证上下文保真度；尚无独立持久化 stash。
- F01–F03：Studio 分支、checkpoint、`branch_graph`/`branch_compare`/`branch_merge`（多父谱系、分叉点/公共祖先、预览/CAS）已实现并有核心/路由/真实 daemon 测试，早先直接从 Studio 路径的隔离浏览器跑过双会话、分支预览/合并、跨端读回、归档回收站恢复，最新 `/library` 入口端到端复测亦通过（见验证记录）；旧 MCP fork_at 与 ACP fork 未统一到 Studio 谱系；工作区只还原独立目录，不自动切换仓库。
- R02–R03：Resume/X 暂缓（此前本机运行记录、失败、重试、过期租约回收等实现记录保留，不删）；未实现跨设备运行锁或可靠的 ACP 超时终止；真实 provider 的 native load 未验证。
- L02、C02–C04：智能集合/多归属/规则冲突解释在核心与 CLI 有测试，桌面端只读列表，未完成 桌面端搜索/Inspector 统一；标签/工作区云策略继承与解释、规则预览/CAS、组织同步 opt-in、版本清理与换钥已交付并在临时文件/故障注入后端验证（规则写入不访问云后端、不上传）；仍拒绝活动共享引用的换钥，租约超时安全停，换钥后旧作用域块由 `sivtr sync gc` 回收。未验证真实 S3、多设备离线交错、所有删除路径、部署或发布。
- A01、P01–P02：附件读取返回 base64，桌面端限单文件 16 MiB/批次与 48 MiB 下载并阻止内联 HTML/SVG 渲染；分享不支持的事件要先显式排除；托管分享的服务端接收端审计需要新 Worker（Worker 单测 16 项通过，未部署/未真实外发验证）；未做跨设备彻底清除、密钥托管或真实服务端审计验证；`local-only` 是复制规则，不等同禁止用户主动导出。
- U02–U04：最新真实端到端复测（`/library` 入口、Studio 浏览器、真实 daemon/CLI/stdio MCP、ConPTY TUI）通过，覆盖合成 terminal/claude 会话加载、双会话编辑/复制粘贴/排除/命名视图/分支预览合并与父版本、CLI/MCP 读回及 MCP 权限拒绝、TUI `V`/Enter/`c`/`q`/Ctrl+C、字段隐藏/测试加密、附件上传 SHA、Cloud 仅 `Not configured`、Share 预览披露且无发布按钮。仍未验证：正确密钥的浏览器解密、附件 detach/下载、TUI 主会话列表加载、逐项手工点击全部面板、真实 provider/Resume/X、真实 S3/云后端、外部托管分享发布与审计 Worker 部署、Linux/macOS CI。测试隔离注意：Windows `dirs::home_dir()` 可绕过 `HOME`/`USERPROFILE`，因此每个 provider 都必须保留专用根目录环境变量重定向；验证需设置全部 provider 专用根目录（测试夹具现已覆盖全部 provider 发现根目录，含 `QODER_HOME` / `QODER_CN_HOME`）或预置 sync 状态；最终验收运行仅用合成数据。

## 验证记录（2026-12-18）

- 本轮隔离 Windows GNU workspace：`cargo test --workspace` 1370 pass / 2 ignored；strict clippy（all features）、`cargo fmt`、workspace build 通过。
- 旧 Web（已移除）：146 pass（含真实 CLI + 真实 daemon + Next route 处理器 + stdio MCP 集成）；`tsc`、production build、design tokens 检查通过。
- 隔离审计跟进（Qoder/Qoder Cn）：`QODER_HOME` / `QODER_CN_HOME` 环境变量重定向已补齐（空白值按未设置回退默认 `~/.qoder` / `~/.qoder-cn`），Rust/桌面端测试夹具覆盖全部 provider 发现根目录；qoder 单元测试、`mcp_session_recovery`/`studio_share` 夹具测试、完整 workspace 与旧 Web 套件（已移除）、touched-target clippy、`cargo fmt --check`、`tsc --noEmit` 通过。
- Worker：16 项单测通过（本地单测，不代表已部署）。
- 旧 Web 真实端到端复测（历史记录，仅合成数据，经 `/library` 真实点击进入会话与 Studio；`web/` 已移除）：
  - 合成 `terminal/history-bash`（provider terminal，3 records）与合成 Claude 会话（provider claude，2 records/3 parts）均成功 capture 并加载 revision，无 `unknown/` 或 400。
  - 浏览器多窗格编辑、复制选区/粘贴、排除、保存命名视图 `e2e-base`/`e2e-merged`，donor 分支预览/合并 3 项并记录父版本；CLI 与 stdio MCP 验证 `views`/`history`/`branch_compare`，MCP 拒绝受限操作并返回 `operation not available on this interface`；ConPTY TUI `V` 列出视图、Enter 读取、`c` 创建检查点，Esc+`q` exit 0 且 stderr 0 字节，单独 Ctrl+C 亦 exit 0、stderr 0 字节且无 `Pick cancelled`。
  - 浏览器隐藏产生 `[hidden]`；测试加密产生 CLI 可见的 `sivtr-field-v1:` envelope，密钥不在 DOM/HTML；错误密钥解密后 revision 不变且不泄露密钥；合成附件上传 SHA 与 CLI 一致；Cloud 标签只显示 `Not configured` 与 Refresh；Share 预览披露可用且未出现发布按钮。
- 测试隔离风险：Windows `dirs::home_dir()` 可绕过 `HOME`/`USERPROFILE` 覆盖（known folders），因此 provider 专用根目录环境变量是隔离测试的必需条件；使用真实 CLI/浏览器验证时必须为每个 provider 设置专用根目录（Rust/桌面端测试夹具现已覆盖全部 provider 发现根目录，含 `QODER_HOME` 与 `QODER_CN_HOME`）或预置 sync 状态。此前临时验证在删除临时根目录前曾遇到真实 Zed/DSH 元数据，最终验收运行仅使用合成数据。
- 早先验证：隔离浏览器直接从 Studio 路径跑过双会话、分支预览/合并、跨端读回、归档回收站恢复；ConPTY 下 TUI `V` 与 `c` 成功。
- 未验证边界见上；不声称当前 Linux/macOS CI、真实 S3/真实云后端、真实外发、部署或发布通过。

## 验证记录（2026-12-19，NSH 桌面端迁移）

- 旧 Next.js `web/` 目录已移除：126 个跟踪文件以 `git rm -r web` 删除，未跟踪的 `.next/`、`node_modules/`、`tsconfig.tsbuildinfo` 安全删除；`deploy/cloudflare-share` 公开托管分享 Worker 保留，自带 `src/conversation-view.ts`、`src/conversation.ts`、`src/types.ts`、`src/design-tokens.{ts,json}` 副本，`bun test` 16 pass / 0 fail（104 expect）。
- 桌面端 `desktop/`（Native Shell / NSH 0.10.1，Windows 用 `scoop install nsh` 安装；原生 TSX + Rust 扩展 `desktop/ext/sivtr-native`，连接本地 daemon 协议 8；CLI/TUI 不变；打包应用当前按 `SIVTR_BIN` → 可执行文件同目录 → 仓库 `target/debug|release` 祖先 → `PATH` 查找 `sivtr` CLI）：
  - `nsh check`：✓ Checked sivtr-native；✓ No type errors。
  - `nsh test`：200 pass / 0 failed（含 `ext/sivtr-native` Rust 测试、移植 TypeScript 测试、`App.test.tsx` 无头 shell/Overview/Library/Session 测试）；0 条 `signal was written in an effect` 警告，0 条 unknown-class 警告。
  - `nsh build`：✓ Built App.tsx into `.nsh\out`（957.4 KB js，4.2 MB bytecode，87 assets）。
- 测试/视觉修复：`App.test.tsx` 补齐 `WebSession` / `WebSessionAttachments` / `WebSessionRecords` fake 响应并覆盖真实迁移后的 Session/Library 界面；Overview `SessionRow` 在窄窗口才在前置副标题显示 call number（修复桌面重复）；Studio landing 最近会话 source 行改为 `flex-1 shrink truncate` + `numberOfLines` 约束（长路径不溢出）；Library 桌面表格列改为 `[68px_minmax(220px,1fr)_minmax(56px,0.2fr)_52px_46px_52px_42px_60px_78px_14px]`（1280pt 下 Session 列实测 226pt）；长字符串/哈希依赖 NSH 在约束宽度内换行，flex 行内截断文本补 `shrink`；移除 studio-inspector 遗留空 `breakAll` 类拼接。Studio workbench/附件/分支图/列表 effect 中的同步 signal 写入改为 microtask 或 `linkedSignal`/`computed`，测试告警 397 → 0。
- 仓库检查：`git diff --check`、`cargo fmt --all -- --check` 通过。`cargo test --workspace` 编译通过并已通过 `sivtr` CLI 单测（597 passed / 1 ignored）及多项集成测试（cloud/daemon/MCP/PTY/share/studio 等 `test result: ok`），但在 `sivtr_core` 套件的既有长耗时测试（`share::service::tests::revoking_an_incoming_capability_only_detaches_it`、`workspace::tests::*` 等显示 `has been running for over 60 seconds`）处长时间无进展，约 11 分钟后主动停止，未取得完整 workspace 汇总；未观察到失败项。仅改动注释与测试环境变量表，无 Rust 行为变更。
- 未验证边界：未在真实 NSH 窗口做逐屏人工视觉验收（由父任务/人工验收）；未验证打包产物在无仓库 `target` 且 PATH 无 `sivtr` 的机器上运行；真实 daemon/CLI 集成、Linux/macOS、真实 S3/真实外发、部署或发布仍未验证。

## 验证记录（2026-12-19，原生桌面 UI 重构）

- 原生外壳与资料库（提交 `966ad2a2`）：侧栏改为可调整宽度（默认 224，190–320）的原生侧栏，含 Library（All sessions/Archived/Trashed）、Workspaces/Providers 分面与页脚 Shares/Cloud/Settings；每屏 48px 工具栏与 `SyncStatus` 弹出面板；原生应用菜单、快捷键（`mod+k`/`mod+f`/`mod+b`/`mod+,`/`mod+1/2/3`/`mod+e`/`mod+shift+s`）与命令面板；OS 浅/深色。Library 在宽屏为三窗格工作区（列表 260–460 + 阅读器），Session 为独立路由/阅读器；Overview 移除，Studio 从会话/菜单/命令面板进入。界面与正文使用系统 UI 字体，IBM Plex Mono 仅用于标识、路径、计数、时间等数据。
- Shares/Cloud/Settings 原生样式（本轮）：Shares 改为扁平列表 + 计数条 + 正常大小写表头/语义徽章，保留 Revoke/Detach、peer 只读与全部文案；Cloud 改为扁平状态头 + 摘要/Queue/Connection 分区与未连接引导（setup 命令/复制/重试），保留 `/api/sync` 与队列、覆盖率、内容/分块信息，状态徽章使用正常大小写（测试断言同步为 `Not connected`，原行为断言未削弱）；Settings 保留两栏分类导航并改为扁平分区 + 吸顶保存/状态栏，保留 Cloud、对象存储、S3 凭据（OS keychain、保存后清空掩码字段）、Capture & sync、Editor & hotkey、MCP & embedding、Local archive/卸载会话恢复与 Vacuum/Prune 确认；`console/controls.tsx` 的 FieldRow/DetailRow/CheckRow 同步为原生间距与控件样式。窗口默认尺寸改为 `1200x720`（最小 `360x600`），适配 1280x720/1280x800 逻辑显示区域；`DESIGN.md` 与 `desktop/README.md` 更新为原生桌面方向。
- 校验：`nsh check` 通过（✓ Checked sivtr-native；✓ No type errors）；`nsh build` 通过（✓ Built App.tsx into `.nsh\out`，953.0 KB js / 3.8 MB bytecode / 83 assets）。`nsh test` 在本轮修改完成后完整套件 203 pass / 0 failed（无 unknown-class 或 `signal was written` 告警）；收尾时另一并行 Studio 改造正在修改 `desktop/src/studio/**`，完整套件中 `src/studio/studio-workbench.test.tsx` 暂时失败（均在本轮文件范围外），本轮相关的 `src/console/screens.test.tsx` 6/6 与 `App.test.tsx` 6/6 单独运行通过，待 Studio 改造合入后再重跑完整套件与人工截图验收。

## 发布门槛

1. 仅有类型、计划、模拟 UI 或未接线 helper 不算交付；需能从真实入口操作并有可重复验证。
2. 无损编辑验证父历史字节不变；版本保存验证重启、源变化、CAS、撤销后再编辑。导出验证被排除字段与附件在负载中均不存在。
3. 云端、原生启动、删除以及 workspace 恢复只用临时夹具，禁用真实账户和真实资料。发布、推送、生产环境验证不包含在本任务中。
