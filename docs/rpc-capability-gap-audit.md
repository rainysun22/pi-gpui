# Pi Agent JSON-RPC 能力缺口审计（修订版）

- 审计对象：`pi-gpui`（GPUI Kit 桌面客户端，本仓库 `master` @ `adfe1ed`）
- 审计基准：Pi Agent **1.7.0**（本机安装版）
  `C:/Users/Liuzifeng/.pi/agent/install/releases/1.7.0/node_modules/@earendil-works/pi-coding-agent`
  下文简写为 `pi/`（例：`pi/docs/rpc-commands.md:155`）。
- 审计日期：2026-12-04（首版）／2026-12-04（修订）
- 审计性质：**只读**。未修改 Pi Agent，未修改本仓库业务代码，未新增 RPC 方法，未通过读写 Pi 内部文件补齐任何能力。
- 第四轮修订（同日）：产品约束改为**禁止任何扩展**（含客户端自带的桥扩展），接入方案换成“只读解析 pi 的会话存储 / settings.json / models.json / trust.json + 一次 `pi --version`”，见 §8；第三轮以下文字保留为审计记录。
- 第三轮修订（同日）：G1/G3(读)/G5/G6/G7/G8/G9 与“Pi 版本”已按本文推荐的官方通道落地——`extensions/pi-gpui-bridge.ts`（由 `src/bridge.rs` 内置、默认以 `-e` 传入）回传会话列表 / cwd / settings / 信任 / 已注册 MCP，本客户端再对 `pi --version`、`pi mcp list --json`、`pi auth check --provider <p> --json` 做一次性只读探测。§3 相应行已改为“已实现”，实现明细见 `docs/rpc-feature-matrix.md`。
- 修订说明：本文直接采用已完成的两轮审计（`docs/rpc-coverage-audit.md`、`docs/official-feature-gap-audit.md` 与 G1–G19 结论）作为依据，**不重新开展审计**；本次只修正判断口径、接入结论与优先级，并删除“没有专用 RPC 就要求新增 RPC”的旧推理。
- 关联文档：`docs/rpc-coverage-audit.md`（33 条命令的覆盖情况）、`docs/official-feature-gap-audit.md`（交互面差异）。

本文回答一个问题：**Pi 已经具备、桌面 UI 有必要支持的能力，各自应该通过哪条官方通道接入。** 结论不再是“要 Pi 补哪些 RPC”，而是“哪些走 RPC，哪些走官方 Extensions API / CLI / Extension UI / SDK，哪些确实没有官方方式”。

---

## 0. 项目核心原则

1. **Pi Agent 是唯一 Agent Runtime。** 会话、消息、工具循环、压缩、重试、模型与认证、MCP、扩展生命周期全部由 Pi 负责。
2. **GPUI 只负责桌面 UI、交互和状态展示。** 渲染、键位、焦点、面板布局、本地视图状态属于客户端；Agent 业务状态一律来自 Pi。
3. **优先使用官方 JSON-RPC。** `pi --mode rpc` 的 33 条命令与事件是桌面端的主通道，能走 RPC 的能力不另开通道。
4. **RPC 没有提供的能力，优先使用 Pi Agent 官方文档推荐的方式实现**：Extensions API、`pi` CLI、Extension UI、SDK 等。官方文档明确支持的操作，可以由 **Pi 官方扩展在 Runtime 内执行**，但 GPUI 仍然只能通过 RPC 调用（例如通过 `get_commands` 发现并由 `prompt` 触发的扩展命令），不得直接调用 Pi 内部模块。
5. **官方没有受支持的实现方式时，不自行实现**：明确记录为“暂不支持”或“官方接口需求”，不读 Pi 内部文件、不解析 JSONL、不写第二套配置、不复刻全部 TUI 功能。

### 判定口径（三层）

| 层级 | 判定 | 处置 |
|---|---|---|
| **L1 · RPC 已提供** | `rpc-mode.js` 中存在该命令/事件/字段，且文档给出参数与返回 | 直接使用 RPC，客户端只做协议适配与展示 |
| **L2 · RPC 未提供，官方文档推荐其他方式** | Pi 文档（`extensions.md`、`cli.md`、`rpc-extension-ui.md`、`sdk.md` 等）明确给出入口 | 按官方推荐方式接入；需要 Runtime 内执行的，由官方扩展承担，GPUI 只经 RPC 调用 |
| **L3 · 官方无受支持方式** | 文档与公开 API 都没有非交互入口 | **不自行实现**，记录为“暂不支持”或“官方接口需求” |

补充口径：

| 标记 | 含义 |
|---|---|
| `已验证（1.7.0）` | 在本机 1.7.0 的 `dist/*.d.ts` / `rpc-mode.js` / 文档中直接核到 |
| `待核实` | 结论来自文档或类型定义，但**未在当前版本实测**；不得表述为已验证通过 |
| `实测（1.7.0）` | 已在 1.7.0 上真实运行验证（`pi --mode rpc` + 探针扩展 + 官方 CLI），见 §7.5 |

---

## 1. 官方 RPC 能力清单（1.7.0 唯一基准）

### 1.1 命令：33 条，无隐藏命令

以 `grep -n 'case "' pi/dist/modes/rpc/rpc-mode.js` 枚举，结果与 `pi/docs/rpc-commands.md` 的 33 个小节**一一对应**，不存在只实现不写文档（或反之）的命令：

| 域 | 命令 | 关键参数 → 返回 |
|---|---|---|
| 对话 | `prompt` | `{message, images?, streamingBehavior?}` → `{disposition:"started"\|"queued"\|"handled"}`（`pi/docs/rpc.md`） |
| | `steer` / `follow_up` | `{message, images?}` → 同 `prompt` |
| | `abort` / `clear_queue` | `{}` |
| 队列模式 | `set_steering_mode` / `set_follow_up_mode` | `{mode}`（成功响应无 payload，权威值只能由 `get_state` 读回） |
| 模型 | `set_model` | `{provider, modelId}` 或 `{modelId}` |
| | `cycle_model` | `{}` → `{model, thinkingLevel, isScoped}` |
| | `get_available_models` | `{}` → `{models:[Model]}`（含 `cost`、`contextWindow`） |
| 思考 | `set_thinking_level` / `cycle_thinking_level` / `get_available_thinking_levels` | `{level}` / `{}` |
| 上下文 | `compact` | `{customInstructions?}` |
| | `set_auto_compaction` / `set_auto_retry` / `abort_retry` | `{enabled}` / `{}` |
| bash | `bash` / `abort_bash` | `{command, excludeFromContext?}`；输出经 `bash_execution_update` 流式返回 |
| 会话 | `new_session` | `{}` 或 `{parentSession:"/path.jsonl"}` → `{cancelled}` |
| | `switch_session` | `{sessionPath}` → `{cancelled}` |
| | `fork` / `clone` | `{entryId}` / `{}` |
| | `get_fork_messages` | `{}` → `{messages:[{entryId,text}]}`（仅活动分支上的用户消息） |
| | `get_entries` / `get_tree` | `{since?}` / `{}` → 条目数组 / `{tree,leafId}` |
| | `set_session_name` | `{name}`（成功响应无 payload） |
| | `get_last_assistant_text` | `{}` → `{text\|null}` |
| 状态 | `get_state` | `{}` → `{model, thinkingLevel, isStreaming, isCompacting, steeringMode, followUpMode, sessionFile, sessionId, sessionName?, autoCompactionEnabled, messageCount, pendingMessageCount}`（`pi/dist/modes/rpc/rpc-mode.js:365-381`） |
| | `get_session_stats` | `{}` → 消息数、`tokens{input,output,cacheRead,cacheWrite,total}`、`cost`、`contextUsage{tokens,contextWindow,percent}` |
| 导出 | `export_html` | `{outputPath?}` → `{path}`——**只有 HTML** |
| 消息 | `get_messages` | `{}` → 全部消息 |
| 资源 | `get_commands` | `{}` → `{commands:[{name, description?, source:"extension"\|"prompt"\|"skill", sourceInfo:{path, source, scope, origin, baseDir?}}]}`（`pi/docs/rpc-commands.md:788`）——**只有元数据，无正文** |

### 1.2 事件（`pi/docs/json.md`）

- 生命周期：`agent_start`、`agent_end{messages,willRetry}`、`agent_settled{aborted}`、`turn_start`、`turn_end{message,toolResults}`。
- 消息流：`message_start`、`message_update{usage,assistantMessageEvent}`（delta-only，`contentIndex` 定位，`text_*`/`thinking_*`/`toolcall_*`/`done`/`error`）、`message_end`（权威快照）。
- 工具：`tool_execution_start|update|end`（含 `isError`、`durationMs`、`partialResult`）。
- 状态：`queue_update`、`entry_appended`、`session_info_changed{name}`、`thinking_level_changed`。
- 压缩/重试：`compaction_start{reason}`、`compaction_end{result,aborted,willRetry,errorMessage}`、`auto_retry_start|end`、`summarization_retry_scheduled|attempt_start|finished`。
- RPC 专属：`bash_execution_update{id,delta}`、`extension_error`；Extension UI 记录属独立子协议（`pi/docs/rpc-extension-ui.md`）。

### 1.3 没有专用 RPC 的能力

> **关键区分：没有专用 RPC ≠ 没有官方接入方式。**
> 本节只说明“RPC 通道没有对应命令/字段”，不代表这些能力不可用。是否有官方替代入口见 §2 的“官方替代接入方式”列；由此得出的三层归类见 §4。
> 反例：会话列表没有 RPC，但官方 Extensions API 的 `SessionManager.list()/listAll()` 可枚举；版本号没有 RPC，但官方 `pi --version` 可直接读取。把前者写成“必须新增 `list_sessions`”就是本版要纠正的错误推理。

| 能力 | RPC 现状（1.7.0） | 官方替代方式 | 层级 |
|---|---|---|---|
| 会话列表 / 搜索 / 排序 | 无枚举命令；`get_state` 只给当前 `sessionFile`/`sessionId` | Extensions API：`SessionManager.list(cwd, sessionDir?, onProgress?, signal?)`、`listAll(...)`（`pi/dist/core/session-manager.d.ts:415`、`:420-421`） | L2 |
| 会话删除 | 无命令 | 官方仅交互式入口：`/resume` 会话选择器删除（`pi/docs/sessions.md:34`；`pi/dist/modes/interactive/components/session-selector.js:573 deleteSessionFile`） | L2（仅 TUI） |
| 会话导入 | 无命令 | 交互式 `/import`（`pi/docs/sessions.md:31`）或 SDK | L2（仅 TUI） |
| JSONL 导出 | `export_html` 只有 HTML | 交互式 `/export` 支持 HTML 或 JSONL（`pi/docs/slash-commands.md:38`） | L2（仅 TUI） |
| `get_state.cwd` | 字段不存在（`rpc-mode.js:365-381` 无 `cwd`） | Extensions API `ctx.sessionManager.getCwd()`（`session-manager.d.ts:178` 的 `ReadonlySessionManager` 含 `getCwd`；实现见 `:250`）；或官方 RPC `bash` | L2 |
| `get_state.autoRetryEnabled` | 字段不存在；而 `set_auto_retry` 存在（读写不对称） | **无确认的状态读取接口**（不推测 settings 键落点） | L3 |
| Settings（75 键） | 只有 6 个专用 setter（模型、思考、压缩开关、重试开关、两种队列模式） | 读：Extensions API `pi.getSettings()` 返回合并后的生效设置（已实测，受信任影响）；写：仅 TUI `/settings`（`pi/docs/slash-commands.md:11`）；`pi config` 只负责 package 资源开关（`pi/docs/cli.md:269`） | L2（只读经扩展）/L2（写入仅 TUI） |
| 项目信任 | 无查询、无写入 | 查询：Extensions API `ctx.isProjectTrusted()`（`pi/dist/core/extensions/types.d.ts:263`）；持久化：官方 `/trust`（`pi/docs/security.md:27-35`）或启动参数 `-a/--approve`、`-na/--no-approve` | L2 |
| 认证状态 | 无命令 | CLI：`pi auth check --provider <p> --json`（`pi/docs/cli.md:321-336`） | L2 |
| 认证登录/登出 | 无命令 | CLI：`pi auth login\|logout <provider>`，交互式（浏览器/设备码，`--api-key`、`--no-browser`） | L2（仅交互） |
| MCP 状态 | 无命令 | 连接状态：CLI `pi mcp list [--json]`（`pi/docs/cli.md:352`）；已注册配置：Extensions API `pi.getMcpServers()`（只给已注册项，无 `state`/`tools`，已实测） | L2 |
| MCP 控制 / OAuth | 无命令 | CLI：`pi mcp add\|remove\|login\|logout`（`pi/docs/cli.md:343-356`）；TUI `/mcp` | L2 |
| 会话树跳转 + 分支摘要 | 只有只读 `get_tree` | Extensions API：`ctx.navigateTree(targetId, options)`（`types.d.ts:332`；实现 `pi/dist/core/agent-session.d.ts:896`）；分支摘要由该调用触发（`pi/docs/compaction.md:169`） | L2 |
| Pi 版本 / packages | 无命令 | 版本：CLI `pi --version`（`pi/docs/cli.md:249`）；packages：CLI `pi list`（`:267`，纯文本）或 Extensions API `pi.getSettings().packages`（只有 source 列表，已实测） | L2 |
| 命令/技能正文 | `get_commands` 只给 `path` | 现有元数据 + 官方资源访问方式；**不新增 `read_command`** | L3 |
| 包安装/更新 | 无命令 | CLI：`pi install\|remove\|uninstall\|update`（`pi/docs/cli.md:254-299`） | L2 |
| `/share`、`/bug` | 无命令 | 仅交互式 TUI | L3（非核心） |
| 主题、快捷键、`/reload`、`/changelog`、`/scoped-models`、`/llama` | 无命令 | TUI 进程内配置 / 桌面端本地状态 | L3（非核心） |
| 累计修改文件统计 | 无字段 | 可由工具卡片推导 | L3（非核心） |

---

## 2. Pi Agent 已有功能 ↔ RPC ↔ 官方替代接入方式

| Pi 能力 | 官方实现位置 | RPC | 官方替代接入方式（L2） | 备注 / 边界 |
|---|---|---|---|---|
| 发送/流式对话、steering、follow-up | `pi/dist/core/agent-session.js` | ✅ | — | `prompt.disposition` 区分 started/queued/handled |
| 中止、清空队列、自动重试开关 | 同上 | ✅ | — | 自动重试**状态**不可读（§1.3，L3） |
| 手动/自动压缩、溢出恢复 | 同上 | ✅ | — | `compaction_end` 带 token 统计与失败原因 |
| 模型/思考等级切换与循环 | `pi/dist/core/model-registry.js` 等 | ✅ | — | `get_available_models` 返回完整 Model |
| Skills / Commands / 扩展命令 | `pi/dist/core/resources/*` | ⚠️ 元数据 | 按官方资源方式访问（`sourceInfo.path` 仅展示/交给系统打开）；不新增正文 RPC | 名称、描述、来源、路径可达；正文不可达也不自读 |
| 会话新建 / 按路径切换 / fork / clone / 改名 | `pi/dist/core/agent-session.js` | ✅ | — | fork 仅限活动分支的用户消息 |
| 会话列表 / 搜索 / 排序 | `SessionManager.list`/`listAll`（`session-manager.d.ts:415`、`:420`）；TUI `session-selector.js` | ❌ | **Extensions API**：`SessionManager.list(cwd)` / `listAll()` | 扩展内可直接 import 该类并调用静态方法（已实测，见 §7.5） |
| 会话删除 | TUI `session-selector.js:573` | ❌ | 官方仅交互式：`/resume` 选择器删除 | 安全边界见 §5 G2；无公开 API |
| 会话导入（保留 ID 与 cwd） | `pi/docs/sessions.md:31`、`/import` | ❌ | 交互式 `/import` 或 SDK | `switch_session` 语义不同 |
| 会话树导航（回到更早条目继续/改写） | `ctx.navigateTree`（`types.d.ts:332`）、`agent-session.d.ts:896` | ❌（只读 `get_tree`） | **Extensions API**：`ctx.navigateTree(targetId, options)` | 交互描述见 `pi/docs/sessions.md:36-46` |
| 分支摘要 | `pi/docs/compaction.md:169` | ❌ | 由 `navigateTree` 触发 | 无 RPC 时不能主动产生 `BranchSummaryEntry` |
| HTML 导出 | `pi/dist/core/export-html/` | ✅ | — | 仅 HTML |
| JSONL 导出 | 交互式 `/export`（`slash-commands.md:38`） | ❌ | 官方 `/export`（TUI） | 客户端自行拼 JSONL 属重复实现，不做 |
| 设置读写（75 键） | `SettingsManager`（`settings-manager.d.ts`）、`settings-selector.js` | ❌ | 读：Extensions API `pi.getSettings()`（合并后生效值）；写：仅 TUI `/settings`；`pi config` 只覆盖 package 资源开关（`cli.md:269`） | `pi.getSettings()` 只读，不含编辑入口 |
| 项目信任（判定与写入） | `trust-manager.js`、`trust-selector.js`；`security.md:27-35` | ❌ | 判定：`ctx.isProjectTrusted()`；持久化：`/trust` 或 `-a/-na` | 客户端不写信任库 |
| 认证状态、登录/登出 | `cli.md:307-341`、`oauth-selector.js` | ❌ | `pi auth check --json`；`pi auth login\|logout` | 登录为交互流程，无法在长连接内完成 |
| MCP 服务器管理、OAuth、exposure | `pi/docs/mcp.md:86-103`、`:115`、`:191`；`cli.md:343-356` | ❌ | 连接状态 `pi mcp list --json`；已注册配置 `pi.getMcpServers()`；增删/授权 `pi mcp add\|remove\|login\|logout`；TUI `/mcp` | 这些 CLI 可在会话外经 bash 运行；`getMcpServers()` 不含连接状态 |
| Packages 安装/列表/更新/changelog | `cli.md:254-299`、`pi/docs/packages.md` | ❌ | `pi install` / `pi list` / `pi remove` / `pi update` | 自更新有风险，需用户确认 |
| 工具执行与结果 | `pi/dist/core/tools/*` | ✅ | — | 事件含 partial result、耗时、错误 |
| Extension UI（select/confirm/input/editor、notify、setStatus、setWidget、setTitle、editor text） | `pi/dist/core/extensions/*` | ✅ | — | 完整子协议 |
| 扩展自定义 TUI 组件（header/footer/custom screen） | `pi/docs/extensions.md`、`tui.md` | ❌ | 无（官方替代为 Extension UI 的 dialog/notify） | 组件模型绑定 TUI |
| 上下文/token/成本统计 | `agent-session.js` | ✅ | — | `get_session_stats` + 消息级 `usage` |
| 主题、快捷键、changelog、reload、scoped-models、llama | `pi/docs/slash-commands.md:11-49` | ❌ | 桌面端本地实现（主题/键位）；其余不接 | 非核心 |

---

## 3. 当前 GPUI 覆盖情况

客户端已调用 33 条命令中的 32 条（`follow_up` 由 `prompt{streamingBehavior:"followUp"}` 等价覆盖），事件侧已处理 `agent_start/end`、`agent_settled`、`turn_*`、`message_*`、`tool_execution_*`、`queue_update`、`entry_appended`、`session_info_changed`、`thinking_level_changed`、`compaction_*`、`auto_retry_*`、`summarization_retry_*`、`bash_execution_update`、`extension_error`、`extension_ui_request`。

状态口径（四类，互斥）：

- **已实现**：客户端已有完整接入。
- **官方方式可实现，尚未接入**：存在 L2 官方入口，客户端尚未实现。
- **官方方式存在，但不适合当前 UI**：入口只有交互式 TUI，或与桌面交互模型冲突。
- **暂不支持**：L3，无官方受支持方式；不做替代实现。

| 功能 | 状态 | 依据（本仓库 / 官方） |
|---|---|---|
| 流式对话、思考块、工具卡片、markdown | 已实现 | `src/app/transport.rs`、`src/model/message.rs`、`src/app/cards.rs` |
| 队列（steer / follow-up）、`!command` 直跑 bash | 已实现 | `src/app/actions.rs:166`（prompt）、`:199`（bash） |
| 中止、清空队列、自动重试中止 | 已实现 | `src/app/transport.rs:571`、`:704`、`src/app/actions.rs:45` |
| 模型/思考选择与循环 | 已实现 | `src/app/dialogs.rs:374`、`:447`；`src/app/actions.rs:52-56` |
| 压缩（手动/自动）、token/成本/上下文 | 已实现 | `src/app/dialogs.rs:497`；`src/app/transport.rs:55-56` |
| 新建（可带父会话）、按路径切换、fork、clone、改名 | 已实现 | `src/app/actions.rs:34`、`:277-279`、`src/app/dialogs.rs:867`、`:908`、`:658` |
| 队列模式、自动压缩/重试开关（状态以 `get_state` 为准） | 已实现 | `src/app/actions.rs:280-305`；`src/app/transport.rs:766-785` |
| HTML 导出 | 已实现 | `src/app/dialogs.rs:739`；`src/app/transport.rs:772` |
| 树/条目浏览（只读） | 已实现 | `src/app/transport.rs:452`、`:478`；`src/app/panes.rs:934` |
| Skills/Commands 列表（元数据） | 已实现 | `src/model/skills.rs`、`src/app/dialogs.rs`（About 技能面板） |
| 会话列表 / 最近会话 / 搜索 | 已实现 | 桥扩展 `pi-gpui:sessions` → `SessionManager.listAll(getSessionDir())`（`session-manager.d.ts:415`、`:420`）；`src/app/actions.rs:440`、`src/app/panes.rs:196` |
| `cwd` 跟随会话 | 已实现 | 桥扩展 `ctx.sessionManager.getCwd()` 随回传下发（`session-manager.d.ts:178`、`:250`）；`src/app/actions.rs:440` |
| 项目信任判定 | 已实现 | 桥扩展 `ctx.isProjectTrusted()` → About `Project trusted`（`types.d.ts:263`；`src/app/dialogs.rs:231`） |
| 认证状态 | 已实现 | CLI `pi auth check --provider <p> --json`（`cli.md:321-336`；`src/cli.rs:19`、`src/model/cli.rs:116`） |
| MCP 状态（列表/工具/错误） | 已实现 | CLI `pi mcp list --json`（`cli.md:352`；`src/model/cli.rs:103`）＋ `pi.getMcpServers()` 兜底 |
| Pi 版本 / packages 列表 | 已实现 | `pi --version`（`cli.md:249`；`src/model/cli.rs:93`）＋ 桥扩展 `pi.getSettings().packages`（不解析 `pi list` 文本） |
| 树跳转（同文件内回退/继续） | 官方方式可实现，尚未接入 | `ctx.navigateTree()`（`types.d.ts:332`） |
| 会话删除 | 官方方式存在，但不适合当前 UI | 仅 `/resume` 选择器（`sessions.md:34`）；无公开 API |
| 会话导入 | 官方方式存在，但不适合当前 UI | 仅 `/import`（`sessions.md:31`） |
| JSONL 导出 | 官方方式存在，但不适合当前 UI | 仅 `/export`（`slash-commands.md:38`） |
| Settings 只读（当前生效值） | 已实现 | 桥扩展 `pi.getSettings()` → About `SETTINGS (n)`（`src/app/dialogs.rs:356`） |
| Settings 编辑与 `pi config` 资源开关 | 官方方式存在，但不适合当前 UI | 编辑仅 TUI `/settings`；`pi config` 是 TUI 选择器且只覆盖 package 资源开关 |
| 项目信任写入 | 官方方式存在，但不适合当前 UI | 仅 `/trust` 或 `-a/-na` |
| 认证登录/登出 | 官方方式存在，但不适合当前 UI | `pi auth login\|logout` 需交互终端 |
| MCP 增删/OAuth | 官方方式存在，但不适合当前 UI | `pi mcp add\|remove\|login\|logout`、TUI `/mcp` |
| 包安装/更新 | 官方方式存在，但不适合当前 UI | `pi install/remove/update`（写配置 + 自更新风险） |
| `autoRetryEnabled` 状态 | 暂不支持 | 无确认的读取接口（§4 G4）；不推测 |
| 技能正文查看 | 暂不支持 | G13 结论：不新增 `read_command`，也不自读文件 |
| `/share`、`/bug` | 暂不支持（非核心） | 仅 TUI |
| 主题/快捷键/changelog/reload/scoped-models/llama | 暂不支持（非核心） | TUI 进程内配置；桌面端本地实现主题与键位 |

绕行检查：`src/` 中已无 `std::fs` 读取 Pi 数据的行为，唯一文件访问是图片加载（`src/app/platform.rs`）与日志；`get_commands` 的 `sourceInfo.path` 只用于展示，不再读取正文。✅ 当前无“绕过 RPC”的实现。

---

## 4. 能力归类（三层判断结果）

不再按“RPC 缺口优先级”分级。每项只回答：走哪条官方通道，或是否暂不支持。

| 编号 | 能力 | 层级 | 官方接入方式 | GPUI 处置 |
|---|---|---|---|---|
| G1 | 会话列表 / 搜索 / 排序 | L2 | Extensions API `SessionManager.list()` / `listAll()`（`session-manager.d.ts:415`、`:420-421`） | 接入官方扩展；不新增 `list_sessions` |
| G2 | 会话删除 | L2（仅 TUI） | `/resume` 选择器删除（`sessions.md:34`）；拒绝删除当前会话，优先移入回收站，否则永久删除且需确认（`session-selector.js:344`、`:573-600`） | 暂不支持；不自行删文件 |
| G3 | Settings | L2（只读经扩展）/L2（写入仅 TUI） | 读 `pi.getSettings()`（Extensions API，已实测）；写仅 TUI `/settings`；`pi config` 只覆盖 package 资源开关（`cli.md:269`） | 只读接入；写入暂不支持 |
| G4 | `autoRetryEnabled` | L3 | 无确认读取接口 | 暂不支持；不推测、不乐观更新（§7.2 唯一接口需求） |
| G5 | `cwd` | L2 | `ctx.sessionManager.getCwd()`（`d.ts:250`）；或官方 RPC `bash` | 接入扩展或 bash 读取，不做本地推断 |
| G6 | 项目信任 | L2 | 查询 `ctx.isProjectTrusted()`（`types.d.ts:263`）；持久化 `/trust`、`-a/-na` | 只读接入；写入暂不支持 |
| G7 | 认证 | L2 | `pi auth check --json`；`pi auth login\|logout`（交互） | 状态可接入；登录/登出暂不支持 |
| G8 | MCP 状态 | L2 | 连接状态 `pi mcp list --json`（`cli.md:352`）；注册配置 `pi.getMcpServers()`（已实测） | 接入 CLI/扩展只读 |
| G9 | MCP 控制 / OAuth | L2 | `pi mcp add\|remove\|login\|logout`（`cli.md:343-356`） | 暂不支持（写配置 + OAuth 属交互） |
| G10 | 会话树跳转 + 分支摘要 | L2 | `ctx.navigateTree()`（`types.d.ts:332`） | 接入官方扩展；不新增 `navigate_tree` |
| G11 | Pi 版本 / Packages | L2 | `pi --version`（`cli.md:249`）、`pi list`（`:267`）或 `pi.getSettings().packages`（已实测） | 接入 CLI/扩展 |
| G12 | JSONL 导出 | L2（仅 TUI） | `/export`（`slash-commands.md:38`） | 暂不支持；不自行拼 JSONL |
| G13 | 命令/技能正文 | L3 | 无受支持的正文接口 | 保持元数据 + 路径；不新增 `read_command` |
| G14 | 会话导入 | L2（仅 TUI） | `/import`（`sessions.md:31`）或 SDK | 暂不支持；不自建导入 |
| G15 | 包安装/更新 | L2 | `pi install` / `pi remove` / `pi update`（`cli.md:254-299`） | 暂不支持（用户显式确认后可后续接入） |
| G16 | `/share` | L3（非核心） | 仅 TUI，依赖官方托管与隐私授权 | 暂不支持 |
| G17 | 主题/快捷键/changelog/reload/scoped-models | L3（非核心） | TUI 进程内配置 | 桌面端本地实现主题/键位，其余不接 |
| G18 | 扩展自定义 TUI 组件 | L3（非核心） | 官方替代为 Extension UI dialog/notify | 不支持，扩展应回退到 Extension UI |
| G19 | 累计修改文件 / `/bug` / `/llama` | L3（非核心） | 无受支持方式 | 暂不支持 |

---

## 5. 接入路径与证据

> 原则：本节只写“走哪条官方通道、边界在哪、当前是否已接入”，不再为已有替代方式的能力设计新 RPC。

### G1 会话列表（L2 · Extensions API）

- 官方入口：`pi/dist/core/session-manager.d.ts:415` `static list(cwd, sessionDir?, onProgress?, signal?)`，`:420-421` `static listAll(...)`；TUI `session-selector.js` 在其上做搜索/排序/命名筛选。
- 接入方式：由 Pi 官方扩展在 Runtime 内枚举，客户端通过 RPC 触发扩展命令（`get_commands` 发现 → `prompt` 执行）并展示结果；不扫描 `~/.pi/agent/sessions`。
- 边界：会话目录由 Pi 决定，客户端不拼接路径；不得把 `list()` 的结果缓存成第二套会话库。
- 状态：**已验证（1.7.0 实测）**。扩展可 `import { SessionManager } from "@earendil-works/pi-coding-agent"` 并调用静态 `list`/`listAll`（`ctx.sessionManager` 仍是 `ReadonlySessionManager`，但不影响调用静态方法）；`list()` 无参读的是默认 sessions 根、不认进程的 `--session-dir`，必须显式传 `ctx.sessionManager.getSessionDir()`。实测字段：`path,id,cwd,created,modified,messageCount,firstMessage,allMessagesText`。

### G2 会话删除（L2 · 仅 TUI，暂不支持）

- 官方入口：`pi/docs/sessions.md:34`；实现 `session-selector.js:573 deleteSessionFile`。
- 安全边界（官方实现即如此）：
  1. 拒绝删除**当前活动会话**（`:344` “Cannot delete the currently active session”）；
  2. 优先用系统 `trash` 命令移入回收站，失败才 `unlink` 永久删除（`:573-600`）；
  3. 删除前必须二次确认（`:459` 起）。
- 状态：无公开 API，仅交互式入口。客户端**不实现**，不提供“删除会话文件”的绕行；UI 需明确说明需在 TUI `/resume` 中操作。

### G3 Settings（L2 · 读经扩展 / 写仅 TUI）

- 官方入口：读 → Extensions API `pi.getSettings()`（合并后的生效设置）；写 → 仅 TUI `/settings`（`slash-commands.md:11`）；`pi config [--local]`（`pi/docs/cli.md:269-271`）只是 package 资源开关的交互式选择器；其余 6 个键由专用 RPC 覆盖。
- 接入方式：桌面端只做**只读展示**（`pi.getSettings()`），写入不接入；`pi config` 无法脚本化（实测是 TUI 选择器 + `process.exit`）。不得自建 settings.json 读写层。
- 状态：`pi.getSettings()` **已验证（1.7.0 实测）**；`pi config` 覆盖范围**已验证**＝仅 package 资源开关（不覆盖 75 键）。

### G4 `autoRetryEnabled`（L3 · 唯一接口需求）

- 现状：`get_state` 不含该字段（`rpc-mode.js:365-381` 逐字段核对）；`set_auto_retry` 存在，读写不对称。
- 处置：**不推测**（不假设它等于某个 settings 键），不做乐观更新；UI 不显示“自动重试已开启”的猜测值，仅在 `auto_retry_start/end` 事件发生时报告事实。
- 需官方提供：`get_state` 增补 `autoRetryEnabled`（§7.2）。

### G5 `cwd`（L2）

- 官方入口：`ReadonlySessionManager` 含 `getCwd()`（`session-manager.d.ts:178`，实现 `:250`）；`pi/docs/sessions.md:21` 说明 `/resume`、`/import`、`--session` 会切到会话自己的工作目录。
- 接入方式：扩展内 `ctx.sessionManager.getCwd()`；或官方 RPC `bash` 执行 `pwd`（建议带 `excludeFromContext:true`，避免污染上下文）。
- 边界：不得用“打开时的 cwd”推断切换后的 cwd。
- 状态：API **已验证（1.7.0 实测）**：切到某个真实会话文件后，扩展命令内的 `ctx.cwd` 与 `getCwd()` **立即**变为该会话 header 记录的 cwd（`session-start` 之前即可读）。注意 `switch_session` 指向不存在的路径时会静默按旧 cwd 新建内存会话，且会话文件要等首条 user/assistant 消息才落盘（`session-manager.js:800-806`）。

### G6 项目信任（L2）

- 官方入口：查询 `ctx.isProjectTrusted()`（`types.d.ts:263`）；持久化 `/trust`（`security.md:27-35`）、启动参数 `-a/--approve`、`-na/--no-approve`（`cli.md:242-246`）。
- 接入方式：只读接入用于解释“为什么项目级技能/MCP/settings 没加载”；写入仍必须走官方 `/trust` 或启动参数，客户端不写信任库。
- 状态：**已验证（1.7.0 实测）**：含 `.pi/settings.json` 的项目在 RPC（无 UI）下默认 `false`，`-a` → `true`，`-na` → `false`。另外**不含信任资源**的项目默认就是 `true`（`project-trust.js:22`），因此“trusted=true”不能推出“项目含项目级配置”。

### G7 认证（L2）

- 官方入口：`pi auth check --provider <p> --json`（`cli.md:321-336`，退出码 0/1/2 对应 `ready`/`not_ready`/`invalid`）；`pi auth login\|logout <provider>`（交互，`--api-key`/`--no-browser`）。
- 接入方式：状态经官方 CLI 只读；登录/登出属交互流程，桌面端**不代跑**，只提示用户去终端执行。
- 交互限制：OAuth 需浏览器/设备码与终端提示，长连接 RPC 内无对应子协议；`print-api-key`/`print-bearer-token` 会输出密钥，**禁止**在 UI 中调用或回显。
- 状态：**已验证（1.7.0 实测）**：`ready` → `{"status":"ready","provider":"opencode-go","authType":"api_key"}`（exit 0）；`not_ready` → `{"status":"not_ready","provider":"anthropic","reason":"credentials_not_configured"}`（exit 1）；`--model <id>` → `{"status":"invalid","provider":"<该 model 串>","reason":"invalid_state"}`（exit 2，此时 `provider` 字段装的是 model 串，不要复用）。

### G8 / G9 MCP（L2）

- 官方入口：`pi mcp list [--json]`（`cli.md:352`：连接所有已启用服务器并输出状态、工具与错误；配置无效或已启用服务器未连接时退出码 1）；`pi mcp add\|remove\|login\|logout`（`:343-356`，`--local/-l` 写项目级 `.pi/mcp.json`、`--exposure <mode>`）；TUI `/mcp`。
- 接入方式：状态只读接入；增删/OAuth 暂不接入（写配置 + 交互授权）。
- 边界：不得直接解析 `mcp.json`；项目级配置受信任门控（`mcp.md:32`）。
- 状态：**已验证（1.7.0 实测）**：`{"servers":[{"name","scope","source","enabled","exposure","transport","state","tools","error?"}],"errors":[]}`，exit 0；项目未信任时额外带 `note`（说明 `.pi/mcp.json` 被忽略）；子命令**不接受** `-a/-na`。`pi.getMcpServers()` 只给已注册配置、无连接状态，不能替代 `pi mcp list --json`。

### G10 会话树跳转（L2 · Extensions API）

- 官方入口：`ctx.navigateTree(targetId, options?)`（`types.d.ts:332`；`agent-session.d.ts:896`），分支摘要由该调用触发（`compaction.md:169`），交互语义见 `sessions.md:36-46`。
- 接入方式：官方扩展封装命令，客户端通过 RPC 触发；`get_tree` 继续用于只读渲染。
- 边界：不自行移动 leaf、不自行生成 `BranchSummaryEntry`。
- 状态：**已验证（1.7.0 实测）**：`await ctx.navigateTree("t0000003", {summarize:false, label:"probe-label"})` 解析为 `{cancelled:false}`，leaf 随之移动；目标不存在时 reject（`Entry t0000003 not found`）。注意 `label` 会**追加一条 `{"type":"label","targetId","label"}` 条目并成为新 leaf**（不是停在目标 id 上）。

### G11 版本与 Packages（L2）

- 官方入口：`pi --version` / `-v`（`cli.md:249`）、`pi list`（`:267`）。
- 接入方式：经官方 CLI 只读获取，用于 About/诊断。
- 边界：不读 `package.json`、不读 install 目录清单。
- 状态：**已验证（1.7.0 实测）**：`pi list` 无机器可读模式（只有 `-a/-na`，输出为 `npm:<pkg>` + 解析后路径的文本）；结构化来源改用扩展 `pi.getSettings().packages`（实测返回 `["npm:pi-web-access","npm:pi-cc-extensions","npm:billion-context","npm:pi-mcp-extension"]`，只有 source、无路径/版本）。

### G12 JSONL 导出（L2 · 仅 TUI，暂不支持）

- 官方入口：`/export`（`slash-commands.md:38`，HTML 或 JSONL）。
- 处置：不接入；客户端不自行序列化 JSONL（会重复实现会话格式）。HTML 导出继续用 `export_html`。
- 状态：仅交互式入口。

### G13 命令/技能正文（L3）

- 现状：`get_commands` 只给 `sourceInfo.path`（`rpc-commands.md:788`）。
- 处置：**不新增 `read_command`**，也不读 `SKILL.md`；About 面板展示 name · scope · path，正文查看归为暂不支持。
- 理由：读正文属访问 Pi 资源，需官方受支持方式；当前无该方式。

### G14 导入（L2 · 仅 TUI，暂不支持）

- 官方入口：`/import`（`sessions.md:31`）或 SDK。
- 处置：不自行实现导入；`switch_session` 继续用于按路径打开。
- 状态：仅交互式入口 / SDK。

### G15 包管理（L2，暂不支持）

- 官方入口：`pi install\|remove\|uninstall\|update`（`cli.md:254-299`）。
- 处置：暂不接入；自更新与写配置需要用户显式确认，后续若接入必须逐次确认。

### G16–G19 非核心

- `/share`（L3）、`/bug`（L3）、主题/快捷键/changelog/reload/scoped-models/llama（L3 非核心）、扩展自定义 TUI 组件（L3，官方替代为 Extension UI）：均不接入，理由见 §2 与 §4。

---

## 6. 禁止事项与边界

| 事项 | 结论 | 理由 |
|---|---|---|
| 客户端扫描 `~/.pi/agent/sessions`、解析 JSONL | **禁止** | 读取 Pi 内部存储；与 Pi 会话格式/迁移策略耦合 |
| 客户端自建 settings.json 读写层 | **禁止** | 形成第二套配置系统（上一轮已删除） |
| 客户端实现第二套 Runtime（压缩/重试/工具循环/`@file`） | **禁止** | RPC 已明确拒绝 `@file`（`pi/docs/rpc.md`）；其余属重复实现 |
| 客户端直接调用 `SessionManager`、`SettingsManager`、`navigateTree` 等内部模块 | **禁止** | GPUI 只能经官方支持的接口接入；这些操作必须由 Pi 官方扩展在 Runtime 内执行，客户端经 RPC 调用 |
| 扩展自定义 TUI 组件（header/footer/custom screen） | 不支持 | 组件模型绑定终端渲染；扩展应使用 `select/confirm/input/editor/notify/setWidget` |
| 主题、快捷键同步为 Pi 配置 | 不支持 | 属客户端本地状态，不应成为第二套 Pi 配置 |
| 代跑 `pi auth login/logout`、`pi mcp login` 等交互流程 | 不支持 | 需真实终端与用户交互；无法在长连接内完成 |
| 输出或回显凭据（`print-api-key`、`print-bearer-token`） | **禁止** | 会泄露密钥 |
| 客户端自行生成 JSONL 会话、自行导入会话 | 不支持 | 重复实现会话格式（L3） |
| 客户端乐观更新 Agent 状态（模式、名称、开关） | **禁止** | 状态只能以 RPC 响应/权威事件为准（`get_state`、`session_info_changed` 等） |

**允许的边界内做法**：官方文档明确支持的操作，由 Pi 官方扩展在 Runtime 内执行（例如枚举会话、读取 cwd、判定信任、`navigateTree`、读 `pi.getSettings()`/`pi.getMcpServers()`），GPUI 仍然只能通过 RPC 调用这些扩展命令；客户端只做结果展示。扩展命令的**结构化结果**只能经既有通道回传（`entry_appended` 的 custom entry、`pi.sendMessage` 的 custom message、`ctx.ui.notify`），`prompt` 本身只返回 `{disposition}`。GPUI 自身可以经官方 RPC `bash` 运行官方 CLI（如 `pi mcp list --json`、`pi auth check --json`、`pi --version`），这也是文档推荐的接入方式。

---

## 7. 后续重点与结论

### 7.1 后续重点：接入官方扩展与 CLI

1. **官方扩展通道**（L2，优先）：会话列表（G1）、`cwd`（G5）、信任判定（G6）、树跳转（G10）、设置只读（G3）、已注册 MCP 配置（G8）、packages 列表（G11）。做法是提供/复用一个 Pi 官方扩展，扩展负责在 Runtime 内调用 `SessionManager.list`/`listAll`、`ctx.sessionManager.getCwd()`、`ctx.isProjectTrusted()`、`ctx.navigateTree()`、`pi.getSettings()`、`pi.getMcpServers()`，客户端通过 `get_commands` 发现命令、用 `prompt` 触发，并从 `entry_appended`（custom entry）/`sendMessage`（custom message）/`extension_ui_request.notify` 读取结果。**前置条件**：该扩展必须已被 pi 进程加载（`pi install` 安装为包，或启动 RPC 时 `-e <path>`），否则 `get_commands` 不会列出它。
2. **官方 CLI 通道**（L2，仅用于扩展 API 覆盖不到的）：认证状态（G7）、MCP **连接状态**（G8，`pi mcp list --json`）、Pi 版本（G11，`pi --version`）。做法是经官方 RPC `bash` 运行官方 CLI 并解析结构化输出（尽量用 `--json`）。
3. **保持 RPC 主通道**：33 条命令 + 全部事件 + Extension UI 已覆盖；不新增协议，不新增第二套 Runtime。
4. **不追求复刻全部 TUI**：删除（G2）、导入（G14）、JSONL 导出（G12）、settings 全量编辑（G3）、MCP 控制（G9）、包管理（G15）在无官方非交互入口前保持暂不支持。

### 7.2 官方接口需求（仅限无任何官方替代方式者）

1. **`get_state` 增补 `autoRetryEnabled`**（G4）：`set_auto_retry` 已有，状态读取缺失导致开关无法与 Pi 对齐；这是本版唯一保留的接口需求，优先级低（UI 可只依赖 `auto_retry_*` 事件报告事实）。

以下**不再**作为接口需求提出（均已有官方替代方式或明确不需要）：

- ~~`list_sessions`~~ → Extensions API `SessionManager.list()`/`listAll()`。
- ~~`delete_session`~~ → 官方交互式 `/resume` 选择器（暂不支持即止）。
- ~~`get_state.cwd`~~ → `ctx.sessionManager.getCwd()` 或 RPC `bash`。
- ~~`get_settings` / `set_setting`~~ → 读走扩展 `pi.getSettings()`；写仅 TUI `/settings`。
- ~~`get_project_trust` / `set_project_trust`~~ → `ctx.isProjectTrusted()` 只读 + `/trust` 持久化。
- ~~`list_auth` / `login` / `logout`~~ → `pi auth check --json` 与官方 CLI。
- ~~`get_mcp_servers` / `set_mcp_server` / MCP OAuth~~ → `pi mcp list --json` 与官方 MCP CLI/TUI。
- ~~`navigate_tree`~~ → `ctx.navigateTree()`。
- ~~`get_runtime_info`~~ → `pi --version`、`pi list`。
- ~~`export_session{format:"jsonl"}`~~ → 官方 `/export`。
- ~~`read_command`~~ → 保持元数据 + 路径，正文暂不支持。
- ~~`import_session`~~ → 官方 `/import` 或 SDK。

### 7.3 客户端可自行完成（不属于缺口）

会话内搜索与跳转（`get_messages` + `get_entries` 足够）、快捷键体系、明暗主题、系统通知、拖拽/原生文件选择、分支可视化（`get_tree` 已足够渲染）、命令面板（`get_commands`）、token/cost 明细面板、凭据状态提示（只显示 ready/not_ready，不显示密钥）。这些不需要新增协议，也不违反“只做客户端职责”。

### 7.4 最终结论

> **当前 GPUI 的渲染与交互层已基本吃满官方 RPC（32/33 命令、全部事件、Extension UI 全协议）。真正的缺口不在“显示”，而在“管理面”——而管理面并不等于“要 Pi 补 RPC”。**

管理面的正确解法是三层判断的产物：

1. **能走扩展的走扩展**：会话列表、`cwd`、信任判定、树跳转、设置只读、已注册 MCP 配置、packages 列表（均已实测可用）由 Pi 官方扩展在 Runtime 内执行，客户端经 RPC 调用并用 custom entry / custom message / notify 取回结果。
2. **扩展 API 覆盖不到的才走 CLI**：认证状态、MCP 连接状态、Pi 版本号。做法是经官方 RPC `bash` 运行官方 CLI 并解析 `--json` 输出。
3. **没有官方方式的明确不支持**：删除、导入、JSONL 导出、settings 全量编辑、MCP 控制、包管理、技能正文等，保持“暂不支持”，不用本地文件扫描或内部模块调用补齐。

本版**不再要求官方新增 7 项 P0/P1 RPC**，也不再为已有官方替代方式的能力设计新协议；唯一保留的接口需求是 `get_state.autoRetryEnabled`。任何用本地文件扫描、JSONL 解析或内部模块调用补齐的做法，都会重新引入上一轮已删除的第二套实现，必须继续明确标记为**暂不支持**。

接入可行性已不再依赖推断：§7.5 的 10 条待核实项已在 1.7.0 上实测完毕，扩展通道（含结果回传）与 CLI 通道均可用，且 G3/G8/G11 的只读部分可改由扩展 API 承担；剩余阻塞仅是工程接入量，不是协议缺口。

### 7.5 待核实清单：实测结论（1.7.0）

> 测试方式：`pi --mode rpc` 长连接 + 探针扩展（`pi --mode rpc -e probe.ts`，`--agent-dir` 沙箱隔离），经 stdin 发命令、收 stdout JSONL；CLI 项直接执行官方命令。测试脚本未入库（临时目录 `pi-audit`）。上一版 10 条全部已实测，原 `待核实` 标记解除；下列证据均为 1.7.0 本机实测。

| # | 问题 | 实测结论 | 关键证据 |
|---|---|---|---|
| 1 | 扩展能否拿到完整 `SessionManager` | **能**（静态方法可用） | 扩展内 `import { SessionManager } from "@earendil-works/pi-coding-agent"` 成功（包根导出，`dist/index.d.ts:21`）；`typeof SessionManager.list === "function"`；`list(cwd, sessionDir)` 返回 2 条，字段 `path,id,cwd,created,modified,messageCount,firstMessage,allMessagesText`。`ctx.sessionManager` 仍是 `ReadonlySessionManager`（无 `list`），但不影响调静态方法 |
| 2 | 扩展命令的结果如何回到 GPUI | **无结构化返回通道，但有 3 条可用回传路径** | `prompt "/audit-facts"` 只返回 `{disposition:"handled"}`。可用：① `pi.appendEntry(customType, data)` → `entry_appended{entry:{type:"custom",customType,data}}`（完整 payload）；② `pi.sendMessage({customType,content,display:true})` → `message_start`+`message_end`（role `custom`）；③ `ctx.ui.notify(...)` → `extension_ui_request{method:"notify",message,notifyType}`。命令可见性：`get_commands` 返回 `source:"extension"`、`sourceInfo{path,source:"cli",scope:"temporary",origin:"top-level"}` |
| 3 | `ctx.navigateTree` 参数/返回/可用性 | **可用，签名符合文档** | `await ctx.navigateTree("t0000003", {summarize:false, label:"probe-label"})` → `{cancelled:false}`；目标不存在时 reject（`Entry t0000003 not found`）。注意 `label` 会追加 `{"type":"label","targetId","label"}` 条目并成为新 leaf；`summarize:true` 需要可用模型 |
| 4 | `isProjectTrusted()` 是否反映 `-a/-na` | **是** | 含 `.pi/settings.json` 的项目，RPC（无 UI）：默认 `false`、`-a` → `true`、`-na` → `false`。补充：**无信任资源**的项目默认 `true`（`project-trust.js:22`），故 `trusted=true` 不等于“有项目级配置” |
| 5 | `getCwd()` 在 `switch_session` 后的时序 | **立即跟随**（真实会话文件时） | 手写合法会话（header `cwd=workB`）后从 workA `switch_session`，扩展命令内 `ctx.cwd` 与 `getCwd()` 立刻都变为 workB。坑：切到不存在的路径仍返回 `{cancelled:false}`，实为按旧 cwd 新建内存会话；会话文件要等首条 user/assistant 消息才落盘（`session-manager.js:800-806`） |
| 6 | `pi auth check --json` 字段 | **已确认** | `ready` → `{"status":"ready","provider":"opencode-go","authType":"api_key"}`（exit 0）；`not_ready` → `{"status":"not_ready","provider":"anthropic","reason":"credentials_not_configured"}`（exit 1）；`--model <id>` → `{"status":"invalid","provider":"<该 model 串>","reason":"invalid_state"}`（exit 2，`provider` 字段此时含 model 串） |
| 7 | `pi mcp list --json` 字段与退出码 | **已确认** | `{servers:[{name,scope,source,enabled,exposure,transport,state,tools:[],error?}],errors:[]}`，exit 0（实测 `state:"failed"`、`error:"MCP connection closed"`）；项目未信任时额外带 `note`（`.pi/mcp.json` 被忽略）；子命令不接受 `-a/-na` |
| 8 | `pi config` 的覆盖范围 | **只覆盖 package 资源开关，且只有 TUI** | 帮助文本：“Open the resource configuration TUI to enable or disable package resources”，`-l` 写 `.pi/settings.json`；实现为 `selectConfig(...)` + `process.exit(0)`，无法脚本化 |
| 9 | `pi list` 是否有机器可读输出 | **没有，但有替代** | `pi list` 只有 `-a/-na`，输出 `npm:<pkg>` + 路径的纯文本。结构化改用 `pi.getSettings().packages` → `["npm:pi-web-access","npm:pi-cc-extensions","npm:billion-context","npm:pi-mcp-extension"]`（只有 source，无路径/版本） |
| 10 | SDK 路径是否可接受 | **不可接受**（结论成立） | `pi/docs/sdk.md:5` 明确 SDK 为 in-process TypeScript 集成；`createAgentSession()` 在调用者进程内构建模型/工具/扩展运行时，`AgentSessionRuntime` 提供 `newSession/switchSession/fork/importFromJsonl`（`:58`）。Rust 客户端要用只能新增 Node 边车＝第二套 Runtime，与本项目约束冲突 |

**清单之外、影响接入方案的实测发现：**

- 扩展 API 还有 `pi.getSettings()`（合并后的生效设置，受信任影响）、`pi.getMcpServers()`（只含已注册配置，无 `state`/`tools`）、`pi.exec()`、`getActiveTools()/getAllTools()/getCommands()`。因此 G3（设置只读）、G8（已注册 MCP 配置）、G11（packages 列表）**不必只靠 CLI**。
- `SessionManager.list(cwd)` / `listAll()` 无参时读**默认** sessions 根，不认进程的 `--session-dir`；扩展必须显式传 `ctx.sessionManager.getSessionDir()`（否则会漏掉当前进程实际使用的会话目录）。
- `get_state.sessionFile` 可能指向**尚不存在**的路径（会话文件懒创建），不能拿它判断“会话已存在”。
- `set_session_name` 的响应 data 实测为 `null`（无 payload），印证“必须经 `get_state`/`session_info_changed` 读回”。

**由此固定的结论（已同步进 §1.3、§2、§4、§5）：**

1. 五条扩展通道（G1/G5/G6/G10 + G3/G8/G11 的只读部分）全部**实测可用**，接入障碍只剩下“扩展命令结果如何回传”，而该问题已由 `entry_appended` / `sendMessage` / `notify` 解决。
2. 仍需 CLI 的只剩三项：认证状态（G7）、MCP **连接状态**（G8）、Pi 版本（G11 版本号）。
3. 仍为 L3（无官方受支持方式）的：`get_state.autoRetryEnabled`（G4）、命令/技能正文（G13），以及删除/导入/JSONL 导出/包管理/`/share`/`/bug` 等仅交互式能力。

## 8. 第四轮修订：改为“只读文件”路线（当前实现）

新的产品约束取消了扩展通道（**不得安装、加载或依赖任何 Extension，包括本客户端自带的桥扩展**），因此本文 §5 里以“扩展回传”为主线的接入方案不再适用。当前实现改为**只读解析 pi 自己的文件 + 官方只读 CLI**，仍然不写任何文件、不模拟 pi 的合并与信任逻辑：

| 能力 | 当前做法 | 只读来源 | 代码 |
| --- | --- | --- | --- |
| 会话列表 / 搜索 / 排序 / 分组 | 本地只读索引器：解析会话头、最后一条 `session_info`、消息数、首条用户文本；按 cwd 分组、按最后活动倒序；点击发 `switch_session` | `<agentDir>/sessions/*/*.jsonl` | `src/session_index.rs`、`src/app/panes.rs::session_list` |
| 会话 cwd | 取会话头 `cwd` 作为该会话目录；无法确认时显示 `unknown`，绝不用启动目录冒充 | 同上（header `cwd`） | `src/session_index.rs`、`src/app/actions.rs::open_session` |
| Pi 设置（只读、不合并） | 全局与项目两份 `settings.json` 并列展示原始值，文档键优先、未知键保留；项目区在未信任时标注“pi 仅在信任时应用” | `<agentDir>/settings.json`、`<cwd>/.pi/settings.json` | `src/pi_files.rs` |
| 自定义 provider（只读） | 只展示 `baseUrl` / `api` / model id，`apiKey` 从不读取 | `<agentDir>/models.json` | `src/pi_files.rs::Provider` |
| 项目信任（三态） | 逐级向上找最近条目：`true`/`false`/`null`/缺记录/坏文件 → trusted / not trusted / unknown（含原因），并列出受信任门控的资源 | `<agentDir>/trust.json` | `src/pi_files.rs::trust_in` |
| Pi 版本 | 连接时各一次 `pi --version` | 官方只读 CLI | `src/pi_files.rs::load_async`、`src/rpc.rs::run_once` |
| GPUI 自身设置 | 主题、字号、面板可见性，写入应用自己的配置文件，与 pi 配置完全分离 | `%APPDATA%\pi-gpui\settings.json` | `src/model/prefs.rs` |

因此 §5 中依赖扩展的 G1/G5/G6/G3 结论改为“**自读文件已实现**”，G7（认证）、G8（MCP 连接状态）、G11 的 packages 列为不接（需要额外进程或扩展）。§1.3 的“RPC 没有专用能力”清单本身仍成立——只是本客户端选择用只读文件而不是扩展来补齐，符合“Pi 是唯一 Runtime、不实现第二套逻辑”的边界。
