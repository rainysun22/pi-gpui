# Pi Agent JSON-RPC 能力缺口审计

- 审计对象：`pi-gpui`（GPUI Kit 桌面客户端，本仓库 `master` @ `1e014b2`）
- 审计基准：Pi Agent **1.7.0**（本机安装版）
  `C:/Users/Liuzifeng/.pi/agent/install/releases/1.7.0/node_modules/@earendil-works/pi-coding-agent`
  下文简写为 `pi/`（例：`pi/docs/rpc-commands.md:155`）。
- 审计日期：2026-12-04
- 审计性质：**只读**。未修改 Pi Agent，未修改本仓库业务代码，未新增 RPC 方法，未通过读写 Pi 内部文件补齐任何能力。
- 关联文档：`docs/rpc-coverage-audit.md`（33 条命令的覆盖情况）、`docs/official-feature-gap-audit.md`（交互面差异）。本文只回答一个问题：**Pi 已经具备、桌面 UI 有必要支持、但官方 RPC 没有暴露的能力有哪些。**

判定口径：

| 取值 | 含义 |
|---|---|
| `RPC 已暴露` | 官方 `rpc-mode.js` 中存在该命令/事件/字段，且文档给出参数与返回 |
| `RPC 缺失` | Pi 内部有实现（`dist/core/*`），但 `pi --mode rpc` 无任何命令/事件/字段可达 |
| `TUI 专属` | 只在交互式 TUI 或 `pi` CLI 中实现，RPC 无入口 |
| `待核实` | 文档与源码未能给出确定结论，不作为事实使用 |

---

## 1. 官方 RPC 能力清单（1.7.0 唯一基准）

### 1.1 命令：33 条，无隐藏命令

以 `grep -n 'case "' pi/dist/modes/rpc/rpc-mode.js` 枚举，结果与 `pi/docs/rpc-commands.md` 的 33 个小节**一一对应**，不存在只实现不写文档（或反之）的命令：

| 域 | 命令 | 关键参数 → 返回 |
|---|---|---|
| 对话 | `prompt` | `{message, images?, streamingBehavior?}` → `{disposition:"started"\|"queued"\|"handled"}`（`pi/docs/rpc.md`） |
| | `steer` / `follow_up` | `{message, images?}` → 同 `prompt` |
| | `abort` / `clear_queue` | `{}` |
| 队列模式 | `set_steering_mode` / `set_follow_up_mode` | `{mode}` |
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
| | `set_session_name` | `{name}` |
| | `get_last_assistant_text` | `{}` → `{text\|null}` |
| 状态 | `get_state` | `{}` → `{model, thinkingLevel, isStreaming, isCompacting, steeringMode, followUpMode, sessionFile, sessionId, sessionName?, autoCompactionEnabled, messageCount, pendingMessageCount}`（`pi/docs/rpc-commands.md:155-183`） |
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

### 1.3 RPC 明确拿不到的数据

`pi/docs/rpc-commands.md` 与 `rpc-mode.js` 中均无入口，逐项核对如下：

1. 会话列表、搜索、排序、删除（`list_sessions` / `delete_session` 不存在）。
2. 会话导入（`/import`）、JSONL 导出（`export_html` 只有 HTML）。
3. `get_state` 不含 `cwd`、不含 `autoRetryEnabled`（而 `set_auto_retry` 存在，读写不对称）。
4. settings（75 个键，`grep -c '^| \`' pi/docs/settings.md`）整体无读取/写入命令，只有 6 个专用 setter（模型、思考、压缩开关、重试开关、两种队列模式）。
5. 项目信任（trust）的查询与写入。
6. 认证状态与登录（`/login`、`pi auth check --json` 均无 RPC 形式）。
7. MCP：服务器列表、状态、启用/禁用、exposure、OAuth 登录/登出（仅 `pi mcp ...` CLI 与 TUI `/mcp`）。
8. Packages：安装列表、版本、更新、changelog；Pi 自身版本号。
9. 会话树**跳转**（只有只读 `get_tree`，没有 `navigateTree` 入口）。
10. 命令/技能正文（`get_commands` 只给 `path`）。
11. `/share`（上传会话并返回 viewer 链接）、`/bug`。
12. 主题、快捷键、changelog、`/reload`、`/scoped-models`、`/llama` 等 TUI 设置面。
13. 累计修改文件（`branchSummary` 的 cumulative file tracking，`pi/docs/compaction.md:200`）没有统计字段。

---

## 2. Pi Agent 已有功能 ↔ RPC 暴露情况

| Pi 能力 | 官方实现位置 | RPC | 备注 |
|---|---|---|---|
| 发送/流式对话、steering、follow-up | `pi/dist/core/agent-session.js` | ✅ | `prompt.disposition` 区分 started/queued/handled |
| 中止、清空队列、自动重试开关 | 同上 | ✅ | 自动重试**状态**不可读（§1.3-3） |
| 手动/自动压缩、溢出恢复 | 同上 | ✅ | `compaction_end` 带 token 统计与失败原因 |
| 模型/思考等级切换与循环 | `pi/dist/core/model-registry.js` 等 | ✅ | `get_available_models` 返回完整 Model |
| Skills / Commands / 扩展命令 | `pi/dist/core/resources/*` | ⚠️ 元数据 | 名称、描述、来源、路径可达；**正文不可达** |
| 会话新建 / 按路径切换 / fork / clone / 改名 | `pi/dist/core/agent-session.js` | ✅ | fork 仅限活动分支的用户消息 |
| 会话列表 / 搜索 / 重命名 / 删除（`/resume` 选择器） | `pi/dist/core/session-manager.js:608`（`listSessionsFromDir`）、`:1489`、`:1504`；UI 为 `pi/dist/modes/interactive/components/session-selector.js` | ❌ | `pi/docs/sessions.md:34`：“The session picker lets you search, rename, and delete sessions.” |
| 会话导入（保留 ID 与 cwd） | `pi/docs/sessions.md:31`、`/import` | ❌ | `switch_session` 可按路径打开，但语义不同 |
| 会话树导航（回到更早条目继续/改写） | `pi/dist/core/agent-session.js:3371`（`async navigateTree(targetId, options = {})`）；UI `tree-selector.js` | ❌（只读 `get_tree`） | `pi/docs/sessions.md:36-46` 描述完整交互 |
| 分支摘要（离开分支时总结） | `pi/docs/compaction.md:169` | ❌（仅由 `navigateTree` 触发） | 无 RPC 时无法主动产生 `BranchSummaryEntry` |
| HTML 导出 | `pi/dist/core/export-html/` | ✅ | 仅 HTML |
| JSONL 导出 / share / bug | `/export`、`session-share.js`、`bug-report.js` | ❌ | TUI 专属 |
| 设置读写（75 键） | `pi/dist/core/settings-manager.js:196`（`SettingsManager`）、`settings-selector.js` | ❌ | 仅 6 个专用 setter |
| 项目信任（trust）判定与写入 | `pi/dist/core/trust-manager.js`、`trust-selector.js`；`pi/docs/security.md:27-35` | ❌ | 直接决定项目级 settings / `.pi/mcp.json` / 技能是否加载 |
| 认证状态、登录、登出 | `pi/docs/cli.md:307`（`pi auth ...`）、`oauth-selector.js` | ❌ | `pi auth check --json` 已给出稳定结构 |
| MCP 服务器管理、OAuth、exposure | `pi/docs/mcp.md:86-103`、`:115`、`:191`；`pi/docs/cli.md:343` | ❌ | 文档明确“these commands work outside a session, so agents can run them through bash” |
| Packages 安装/列表/更新/changelog | `pi/docs/cli.md:254-299`、`pi/docs/packages.md` | ❌ | CLI 专属 |
| 工具执行与结果 | `pi/dist/core/tools/*` | ✅ | 事件含 partial result、耗时、错误 |
| Extension UI（select/confirm/input/editor、notify、setStatus、setWidget、setTitle、editor text） | `pi/dist/core/extensions/*` | ✅ | 完整子协议 |
| 扩展自定义 TUI 组件（header/footer/custom screen） | `pi/docs/extensions.md`、`tui.md` | ❌ | 组件模型绑定 TUI，桌面端无法等价 |
| 上下文/token/成本统计 | `agent-session.js` | ✅ | `get_session_stats` + 消息级 `usage` |
| 主题、快捷键、changelog、reload、scoped-models、llama | `pi/docs/slash-commands.md:11-49` | ❌ | TUI 进程内配置 |

---

## 3. 当前 GPUI 覆盖情况

客户端已调用 33 条命令中的 32 条（`follow_up` 由 `prompt{streamingBehavior:"followUp"}` 等价覆盖），事件侧已处理 `agent_start/end`、`agent_settled`、`turn_*`、`message_*`、`tool_execution_*`、`queue_update`、`entry_appended`、`session_info_changed`、`thinking_level_changed`、`compaction_*`、`auto_retry_*`、`summarization_retry_*`、`bash_execution_update`、`extension_error`、`extension_ui_request`。

| 功能 | 状态 | 依据（本仓库） |
|---|---|---|
| 流式对话、思考块、工具卡片、markdown | 已支持 | `src/app/transport.rs`、`src/model/message.rs`、`src/app/cards.rs` |
| 队列（steer / follow-up）、`!command` 直跑 bash | 已支持 | `src/app/actions.rs:166`（prompt）、`:199`（bash） |
| 中止、清空队列、自动重试中止 | 已支持 | `src/app/transport.rs:571`、`:704`、`src/app/actions.rs:45` |
| 模型/思考选择与循环 | 已支持 | `src/app/dialogs.rs:374`、`:447`；`src/app/actions.rs:52-56` |
| 压缩（手动/自动）、token/成本/上下文 | 已支持 | `src/app/dialogs.rs:497`；`src/app/transport.rs:55-56` |
| 新建（可带父会话）、按路径切换、fork、clone、改名 | 已支持 | `src/app/actions.rs:34`、`:277-279`、`src/app/dialogs.rs:867`、`:908`、`:658` |
| HTML 导出 | 已支持 | `src/app/dialogs.rs:739`；`src/app/transport.rs:772` |
| 树/条目浏览（只读） | 已支持 | `src/app/transport.rs:452`、`:478`；`src/app/panes.rs:934` |
| Skills/Commands 列表（元数据） | 已支持 | `src/model/skills.rs`、`src/app/dialogs.rs`（About 技能面板） |
| 会话列表 / 最近会话 / 搜索 / 删除 | **未支持** | `src/app/panes.rs:275` 明确注释“pi exposes `switch_session`/`new_session` but no session list” |
| 设置读取/编辑 | **未支持** | 仅使用 `get_state` 暴露的 6 个开关 |
| 项目信任 | **未支持** | 无入口 |
| 认证/登录 | **未支持** | 无入口 |
| MCP 状态与管理 | **未支持** | 无入口；About 面板已删除 MCP 区 |
| Packages / Pi 版本 | **未支持** | About 面板显式声明“protocol does not expose them” |
| 树跳转、分支摘要 | **未支持** | 只能 fork 到新会话 |
| 技能正文查看 | **未支持** | 1e014b2 删除了本地读取正文的实现（无 RPC 依据） |

绕行检查：`src/` 中已无 `std::fs` 读取 Pi 数据的行为，唯一文件访问是图片加载（`src/app/platform.rs`）与日志；`get_commands` 的 `sourceInfo.path` 只用于展示，不再读取正文。✅ 当前无“绕过 RPC”的实现。

---

## 4. 必要但 RPC 未暴露的能力（分级）

| 编号 | 能力 | 级别 | 分级理由 |
|---|---|---|---|
| G1 | `list_sessions`（跨项目会话列表/搜索/排序） | **P0** | 没有它就等于没有会话管理：启动后恢复历史必须手输 `.jsonl` 绝对路径，桌面客户端的主要入口（“继续上次工作”）不可用 |
| G2 | `delete_session` | P1 | 会话选择器的标准动作（`pi/docs/sessions.md:34`）；缺失导致历史只增不减，但可绕过（手动删文件=禁止，故实际不可绕过） |
| G3 | `get_settings`（有效配置只读快照） | P1 | UI 无法解释行为（为什么没自动重试、为什么工具被禁、压缩阈值多少）；75 个键里只有 6 个可通过专用命令读写 |
| G4 | `get_state.autoRetryEnabled` | P1 | 已有 `set_auto_retry` 却无读回，开关状态只能靠本地猜测，重连后必错 |
| G5 | `get_state.cwd` | P1 | `switch_session` 可打开**其他目录**的会话（`pi/docs/sessions.md:21`），客户端 cwd 若不跟随，图片相对路径、`!command` 与新建会话全部错位 |
| G6 | 项目信任查询/写入 | P1 | 未信任项目的 `.pi/mcp.json`、项目 settings、项目技能**静默不加载**（`pi/docs/security.md:27-35`、`mcp.md:32`、`skills.md:65`），桌面端会表现为“功能莫名消失”且无解释、无修复入口 |
| G7 | 认证状态 + 登录/登出 | P1 | 未认证时所有 prompt 失败，桌面端既不能显示“哪个 provider 已就绪”，也不能发起 OAuth，只能让用户去终端 |
| G8 | `get_mcp_servers`（列表 + 连接状态 + 工具） | P1 | MCP 工具是 Pi 的主要扩展面；无法显示连接/错误状态时，工具缺失无法归因（TUI `/mcp` 可看） |
| G9 | `set_mcp_server`（启用/禁用/exposure）与 MCP OAuth | P2 | 配置变更频率低，可先只读；但“本项目禁用某服务器”是 TUI 已有能力 |
| G10 | `navigate_tree` + 分支摘要 | P2 | `/tree` 的“回到旧条目继续/改写”是 Pi 的核心编辑模型；桌面端目前只能用 fork 新建会话近似（丢同文件分支与分支摘要） |
| G11 | Pi 版本 + packages 列表 | P2 | About/诊断需要；“版本未知”会让用户无法判断技能/扩展是否生效 |
| G12 | `export_session{format:"jsonl"}` | P2 | HTML 无法再导入；JSONL 是唯一可回灌格式 |
| G13 | 命令/技能正文 `read_command` | P2 | 桌面端“查看技能内容”是自然需求；当前无 RPC 依据，只能不支持 |
| G14 | `import_session` | P3 | `switch_session` 已能打开任意路径，import 的差异仅在“保留 ID 与 cwd 登记” |
| G15 | 包安装/更新/`update --models` | P3 | 属于低频运维，CLI 足够，且涉及自更新风险 |
| G16 | `/share` 上传会话 | P3 | 依赖官方托管服务与隐私决策，桌面端不宜默认提供 |
| G17 | 主题/快捷键/changelog/reload/scoped-models 配置 | P3 | 桌面客户端的主题与快捷键应本地实现，无需同步 TUI 配置 |
| G18 | 扩展自定义 TUI 组件（header/footer/custom screen） | P3 | 组件模型绑定终端渲染，桌面端无法等价，扩展应回退到 dialog/notify |
| G19 | 累计修改文件、bug report、`/llama` | P3 | 前者可由工具卡片推导，后两者价值/场景极低 |

---

## 5. 关键缺口的证据与建议 RPC 形态

> 原则：只描述“官方应新增什么”，不设计替代协议，不建议客户端读文件/调内部模块。

### G1 会话列表（P0）

- Pi 依据：`pi/dist/core/session-manager.js:608 async function listSessionsFromDir(dir, onProgress, signal)`，`:1489`/`:1504` 已有跨目录聚合与排序；TUI `session-selector.js` 在其上实现搜索/排序/命名筛选。
- 缺失：RPC 无任何会话枚举入口，`get_state` 只给当前 `sessionFile`/`sessionId`。
- 建议：

```json
{"type":"list_sessions","allProjects":true,"query":"auth","sort":"modified","limit":50,"namedOnly":false}
{"type":"response","command":"list_sessions","success":true,
 "data":{"sessions":[{"path":"/…/x.jsonl","id":"…","name":"…?","cwd":"/repo",
   "createdAt":"…","modifiedAt":"…","messageCount":42,
   "firstUserMessage":"…?","parentSession":"…?"}]}}
```

建议附带 `sessions_changed` 事件（新建/删除/改名后推送），避免轮询。

- 不改 Pi 时能否实现：**不能**。扫描 `~/.pi/agent/sessions` 属读取 Pi 内部存储，已被架构约束禁止；`switch_session` 需要预先知道路径，不能枚举。
- 结论：**必须由官方提供**，否则明确“不支持最近会话”。

### G2 会话删除（P1）

- Pi 依据：`pi/docs/sessions.md:34`；TUI 删除走 `session-manager` 的删除路径。
- 建议：`{"type":"delete_session","sessionPath":"…"}` → `{"deleted":true}`；同路径若为当前会话应返回错误（由客户端先 `new_session`）。
- 不改 Pi：无法实现（删除文件=写 Pi 存储）。
- 结论：**需官方**；未提供前 UI 明确灰置。

### G3/G4 设置读取与 `autoRetryEnabled`（P1）

- Pi 依据：`pi/dist/core/settings-manager.js:196 export class SettingsManager`；`pi/docs/settings.md` 列 75 个键，其中 `defaultProjectTrust` 等只能写在 agent 目录；TUI 由 `settings-selector.js` 呈现。
- 缺失：RPC 只有 6 个专用 setter，没有任何读接口；`get_state` 有 `autoCompactionEnabled` 却无 `autoRetryEnabled`（`pi/docs/rpc-commands.md:155-183`）。
- 建议：
  - `get_state` 增补 `autoRetryEnabled`、`cwd`（G5）。
  - 新增 `get_settings {scope?:"effective"}` → 合并后的有效配置（密钥类字段脱敏）+ `settings_changed` 事件。
  - 写入优先做窄接口（如 `set_setting {key,value,scope:"user"|"project"}`），权限与信任校验由 Pi 执行。
- 不改 Pi：**不能**（settings.json 属 Pi 内部配置，读取即违规）。
- 结论：**需官方**；在此之前 About 面板保持“只显示 RPC 事实”。

### G5 `get_state.cwd`（P1）

- Pi 依据：`pi/docs/sessions.md:21` 明确 `/resume`、`/import`、`--session` 会切到**会话自己的工作目录**。
- 影响：客户端 `cwd` 仅在启动时确定；`switch_session` 到其他目录的会话后，图片附件相对路径、`!command`、新会话目录都可能错。
- 建议：`get_state` 增 `cwd`（以及可选的 `sessionDir`、`projectTrusted`）。
- 不改 Pi：可用 `pi --mode rpc` 启动参数控制初始 cwd，但切换后的真实 cwd 无法获知 → **不能**。结论：**需官方**（字段级，成本极低，收益高）。

### G6 项目信任（P1）

- Pi 依据：`pi/dist/core/trust-manager.js`；`pi/docs/security.md:27`“Understand project trust”、`:35`“Resources protected by project trust”；`pi/docs/mcp.md:32` 项目 MCP 配置仅在信任后读取；`pi/docs/skills.md:65` 项目技能同理；TUI 有 `/trust` 与 `trust-selector.js`。
- 缺失：无查询、无写入；桌面端打开新项目时若被判定为“ask”，项目级能力全部缺席且无从解释。
- 建议：

```json
{"type":"get_project_trust","cwd":"/repo"}  // → {"trusted":false,"decision":"ask","protected":["settings","mcp","skills"]}
{"type":"set_project_trust","cwd":"/repo","decision":"always"}   // decision: always|never|ask
```

- 不改 Pi：**不能**（信任库属 Pi 存储）。
- 结论：**需官方**；这是“桌面端看起来坏了”的第一大来源。

### G7 认证（P1 状态 / P2 登录）

- Pi 依据：`pi/docs/cli.md:307` 起 `pi auth check|print-api-key|print-bearer-token`，`auth check --json` 已定义 `ready|not_ready|invalid`；TUI `oauth-selector.js`。
- 建议：
  - `list_auth` → `[{provider, method:"oauth"|"apiKey"|"env", status:"ready"|"not_ready"|"invalid"}]`（**绝不返回密钥**）。
  - `login {provider}` → 事件 `auth_url{url}` / `auth_device_code{code,url}` / `auth_complete{ok,error?}`；`logout {provider}`。
- 不改 Pi：状态不可读（auth.json 禁止读取），登录需要写凭据 → **不能**。
- 结论：状态**需官方**；登录流程可作为 P2 后续。

### G8/G9 MCP（P1 状态 / P2 控制）

- Pi 依据：`pi/docs/mcp.md:86-103`（inspect/change server）、`:191`（OAuth）、`:191` 起 exposure；`pi/docs/cli.md:343` 的 `pi mcp list --json` 已给出“状态+工具+错误”的稳定结构；TUI `/mcp`。
- 建议：

```json
{"type":"get_mcp_servers"}
// → {"servers":[{"name":"fs","scope":"user","transport":"stdio|http","enabled":true,
//     "exposure":"all|…","status":"connected|disconnected|error",
//     "tools":[{"name":"read_file","description":"…"}],"error":"…?","oauth":{"loggedIn":true}}]}
{"type":"set_mcp_server","name":"fs","enabled":false,"scope":"project"}
{"type":"login_mcp","name":"fs"} / {"type":"logout_mcp","name":"fs"}
```

外加 `mcp_status_changed` 事件。
- 不改 Pi：`mcp.json` 读取与 OAuth 凭据写入均属 Pi 存储 → **不能**。
- 结论：状态**需官方（P1）**；控制可延后（P2）。

### G10 树跳转 + 分支摘要（P2）

- Pi 依据：`pi/dist/core/agent-session.js:3371 async navigateTree(targetId, options = {})`；`pi/docs/sessions.md:36-46`；分支摘要见 `pi/docs/compaction.md:169`。
- 建议：`{"type":"navigate_tree","entryId":"…","summarize":true,"customInstructions":"…"}` → `{cancelled}`，并复用 `entry_appended` 或新增 `branch_summary` 事件。
- 不改 Pi：`get_tree` 只读，无法移动 leaf；`fork` 会新建会话，语义不同 → **不能**（fork 可作降级体验）。
- 结论：**需官方**；未提供前 UI 明示“仅浏览，编辑请用 Fork”。

### G11 版本与 packages（P2）

- Pi 依据：`pi/docs/cli.md:254` §Package commands（`pi list`、`pi install`、`pi update --extensions`）、`pi/docs/packages.md:7-33`。
- 建议：`get_runtime_info` → `{version, installPath?, packages:[{source,name,version,scope,resources}]}`。
- 不改 Pi：版本与包清单在 `package.json`/settings 中 → **不能**。
- 结论：**需官方**（只读即可满足 About/诊断）。

### G12 JSONL 导出（P2）

- 建议：把 `export_html` 泛化为 `export_session {format:"html"|"jsonl", outputPath?}`（保留 `export_html` 兼容）。
- 不改 Pi：会话正文由 `get_entries` 可得，理论上客户端可自行拼 JSONL，但那等于**自行实现会话格式**，违反“不重复实现 Pi”约束 → 归为需官方。

### G13 命令正文（P2）

- 依据：`get_commands` 只返回 `sourceInfo.path`（`pi/docs/rpc-commands.md:788`）。
- 建议：`read_command {name}` → `{content, path, baseDir}`，仅限已发现的命令/技能，路径必须落在报告的 `baseDir` 内。
- 不改 Pi：读取 `SKILL.md` 属读 Pi 资源 → **不能**（本轮已因此删除本地正文读取）。
- 结论：**需官方**，否则“技能详情”永久不支持。

---

## 6. 不建议实现的能力（及理由）

| 能力 | 结论 | 理由 |
|---|---|---|
| 扩展自定义 TUI 组件（header/footer/custom screen） | 明确不支持 | 组件模型是终端渲染（`pi/docs/tui.md`），桌面端等价物不存在；扩展应使用 `select/confirm/input/editor/notify/setWidget` |
| 主题、快捷键的 Pi 配置同步 | 明确不支持 | 桌面端主题/快捷键属客户端本地状态，不应成为第二套 Pi 配置 |
| `/changelog`、`/reload`、`/hotkeys` | 不建议 RPC 化 | 桌面端“重启应用/打开帮助”即可覆盖；`/reload` 的资源重载语义在长连接下易与 UI 缓存冲突 |
| `/llama`、本地权重下载 | 明确不支持 | 与桌面客户端定位无关，且属重资产运维 |
| `/share` 上传会话 | P3，默认不做 | 依赖官方托管与隐私授权，应由用户显式在 TUI/CLI 完成 |
| `/bug` 报告 | P3 | 可用系统浏览器打开 issue 模板替代 |
| 客户端自行搜索 `~/.pi/agent/sessions`、解析 JSONL | **禁止** | 读取 Pi 内部存储；且会与 Pi 的会话格式/迁移策略耦合 |
| 客户端自行下发 `@file`、自行实现压缩/重试/工具循环 | **禁止** | RPC 已明确拒绝 `@file`（`pi/docs/rpc.md`），其余属双重 Runtime |
| 客户端自建 settings.json 读写层 | **禁止** | 会形成第二套配置系统（上一轮已删除） |
| `/scoped-models` 编辑 | P3 | `cycle_model` 已按 Pi 的 scope 语义工作，桌面端 picker 展示全量即可 |

---

## 7. 建议与结论

### 7.1 需要官方新增的 RPC（按优先级）

**P0（不做就无法成为可用的桌面客户端）**

1. `list_sessions`（跨项目枚举 + 搜索/排序/命名筛选）+ `sessions_changed` 事件。

**P1（缺了会明显破坏体验或造成“功能凭空消失”）**

2. `delete_session`。
3. `get_state` 增补 `cwd`、`autoRetryEnabled`。
4. `get_settings`（有效配置只读，脱敏）+ 窄写入 `set_setting`。
5. `get_project_trust` / `set_project_trust`。
6. `list_auth`（状态，不含密钥）。
7. `get_mcp_servers`（状态 + 工具 + 错误）。

**P2（完整性收益明确，可排后续版本）**

8. `navigate_tree`（+ 分支摘要）与 `branch_summary` 事件。
9. `get_runtime_info`（版本 + packages）。
10. `export_session{format:"jsonl"}`。
11. `read_command`（技能/命令正文）。
12. `set_mcp_server`（启用/exposure）与 MCP OAuth 的 `login_mcp`/`logout_mcp`。
13. `login`/`logout`（provider）。

**P3（不建议为本阶段目标）**

14. `import_session`、包安装/更新、`/share`、`/bug`、主题/快捷键/`reload`/changelog/scoped-models、累计文件统计。

### 7.2 客户端可自行完成（不属于 RPC 缺口）

会话内搜索与跳转（`get_messages` + `get_entries` 足够）、快捷键体系、明暗主题、系统通知、拖拽/原生文件选择、分支可视化（`get_tree` 已足够渲染）、命令面板（`get_commands`）、token/cost 明细面板。这些不需要新增协议，也不违反“只做客户端职责”。

### 7.3 最终结论

> **当前 GPUI 的渲染与交互层已基本吃满官方 RPC（32/33 命令、全部事件、Extension UI 全协议），真正的缺口不在“显示”，而在“管理面”。**

要让桌面客户端“功能完整、又不重复实现 Pi Runtime”，必须由 Pi Agent 官方补齐 **7 项 P0/P1 RPC**：

1. **`list_sessions`**（P0，唯一真正阻断基本使用的能力）；
2. `delete_session`；
3. `get_state.cwd` 与 `get_state.autoRetryEnabled`；
4. `get_settings`（含窄写入）；
5. `get_project_trust` / `set_project_trust`；
6. `list_auth`（+ 后续 `login`/`logout`）；
7. `get_mcp_servers`。

在这 7 项落地前，桌面端只能保持“能对话、能看会话、能改模型/压缩/导出，但不能管理会话库、配置、信任、认证与 MCP”的状态；任何用本地文件扫描或内部模块调用补齐的做法都会重新引入上一轮已删除的第二套实现，应继续明确标记为**暂不支持**。

### 7.4 待核实

- `switch_session` 是否接受会话目录之外的任意 `.jsonl`（文档只说 `sessionPath`）；影响 G14 的优先级。
- 项目信任被拒绝时，`get_commands` 是否仍返回项目技能元数据（未在 1.7.0 实测）。
- `pi mcp list --json` 的字段是否与建议的 `get_mcp_servers` 一一对应（可作为官方实现该命令的现成结构）。
