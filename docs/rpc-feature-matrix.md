# Pi 能力 ↔ GPUI 实现总表

- 基准：Pi Agent **1.7.0**（`C:/Users/Liuzifeng/.pi/agent/install/releases/1.7.0/…/pi-coding-agent`）+ 本仓库 `master @ e69b18d` + 未提交改动（Workspace 侧栏）。
- **本客户端不加载任何扩展、不传 `-e`**：会话存储、设置与信任由本地只读读取（`src/session_index.rs`、`src/pi_files.rs`），运行时交互仍只有 JSON-RPC；`pi --version` 是唯一额外调用的官方只读 CLI。
- 判断口径：**Pi 是唯一 Runtime；运行时优先 RPC；pi 自己的配置文件与会话存储可只读解析（不写）；不得引入扩展、CLI 管理面或第二套逻辑；没有任何官方读法时记为不接。** 纯 UI 状态（侧栏分组/排序/归档/折叠/别名/手动顺序）存在本客户端自己的 `%APPDATA%\pi-gpui\settings.json`，不碰 pi 的文件。
- 行内 `pi/…` 指 Pi 安装目录，`src/…` 指本仓库代码（含行号）。

| 功能 | GPUI 是否已实现 | GPUI 通过什么方式实现 | 未实现时：官方推荐做法 | 我们的判断 |
|---|---|---|---|---|
| 对话 · 发送消息、流式输出 | ✅ | RPC `prompt`（`src/app/actions.rs:169` 组包）+ `message_start/update/end`、`turn_*`、`agent_*` 事件（`src/app/transport.rs:167`） | — | 已达标 |
| 对话 · steering 插话 | ✅ | 流式中 `prompt` 带 `streamingBehavior:"steer"`（`src/app/actions.rs:186`） | — | 已达标 |
| 对话 · follow-up 排队 | ✅ | 流式中 `prompt` 带 `streamingBehavior:"followUp"`（`src/app/actions.rs:187`）；空闲时等同普通发送 | 官方另有 `follow_up` 命令，仅在“空闲也要排队”时才需要（`pi/dist/core/agent-session.js:1845-1860`） | 已达标：`prompt` 覆盖排队支；`follow_up` 命令暂不需要 |
| 对话 · 压缩期间继续输入 | ✅ | 本地 `HeldQueue` 暂存 + `compaction_end`/`get_state` 后重投（`src/app/actions.rs:149`、`:218`；chip 见 `src/app/panes.rs:375`） | pi 在压缩中直接拒绝 `prompt`（`pi/dist/core/agent-session.js:1722-1724`），RPC 无“排队”动作；TUI 同样在客户端攒（`pi/dist/modes/interactive/interactive-mode.js:383`、`:4112`） | 已达标：属于客户端独占逻辑，不算重复实现 |
| 对话 · 中止、清空队列 | ✅ | RPC `abort` + `clear_queue`，Stop/Esc 串行执行（`src/app/actions.rs:321`、`src/app/transport.rs:582`、`:722`） | — | 已达标 |
| 对话 · 自动重试状态与中止 | ⚠️ 部分 | `auto_retry_start/end` 事件 + `abort_retry`（`src/app/actions.rs:45`）；开关用 `set_auto_retry`（`src/app/panes.rs:886`） | 读取“自动重试是否开启”无官方接口（`get_state` 无 `autoRetryEnabled`） | 开关与中止已达标；**状态读取暂不支持**，不推测 settings 键 |
| 对话 · 复制最后一条回复 | ✅ | RPC `get_last_assistant_text`（`src/app/actions.rs:59`） | — | 已达标 |
| 消息渲染 · markdown/代码/表格 | ✅ | 本地渲染 `src/app/cards.rs` | — | 已达标（属 UI 职责） |
| 消息渲染 · 思考块流式展开 | ✅ | `message_update` 的 `thinking_*` 增量（`src/app/transport.rs:276`）+ `src/app/cards.rs` | — | 已达标 |
| 工具 · 调用卡片、部分结果、耗时、错误 | ✅ | `tool_execution_start/update/end`（`src/app/transport.rs:281`）+ `src/app/cards.rs` | — | 已达标 |
| 工具 · `!command` 直接跑 bash（不进上下文） | ✅ | 官方 RPC `bash`/`abort_bash`，输出经 `bash_execution_update`（`src/app/actions.rs:249`、`src/app/dialogs.rs:553`、`src/app/transport.rs:267`） | — | 已达标 |
| 模型 · 选择、切换、循环、计价/上下文展示 | ✅ | `get_available_models` + `set_model` + `cycle_model`（composer 的模型胶囊 → `src/app/panes.rs::composer_view`；选项对话框 `src/app/dialogs.rs:746`；循环 `src/app/actions.rs:52`） | — | 已达标：入口在输入框工具行（TUI 里 `/model` 的位置），不在设置页 |
| 模型 · 思考等级选择、循环 | ✅ | `get_available_thinking_levels` + `set_thinking_level` + `cycle_thinking_level`（composer 的 thinking 胶囊 → `src/app/panes.rs::composer_view`；选项对话框 `src/app/dialogs.rs:848`；循环 `src/app/actions.rs:56`） | — | 已达标：入口在输入框工具行 |
| 上下文 · 手动压缩（可带指令） | ✅ | RPC `compact`（`src/app/dialogs.rs:460`、`:497`、`src/app/panes.rs:449`） | — | 已达标 |
| 上下文 · 自动压缩开关与进度 | ✅ | `set_auto_compaction`（`src/app/panes.rs:878`）+ `compaction_start/end` 事件驱动指示器与备注（`src/app/transport.rs:359`） | — | 已达标 |
| 上下文 · token/成本/上下文占用 | ✅ | `get_session_stats` + 消息级 `usage`（`src/app/transport.rs:56`、`src/app/dialogs.rs:13`） | — | 已达标 |
| 队列 · steering/follow-up 模式切换 | ✅ | `set_steering_mode`/`set_follow_up_mode`，值以 `get_state` 回读为准（`src/app/actions.rs:352`、`:367`、`src/app/transport.rs:777`） | — | 已达标 |
| 会话 · 新建（空白或按父会话分叉） | ✅ | `new_session`（可带 `parentSession`）（`src/app/dialogs.rs:758`、`:799`、`src/app/actions.rs:34`） | — | 已达标 |
| 会话 · 按路径切换 | ✅ | `switch_session`（`src/app/actions.rs::open_session_path`/`switch_session_to`、`src/app/dialogs.rs` 的按路径对话框） | — | 已达标（侧栏列表点选即按路径切换） |
| 会话 · fork / clone | ✅ | `fork` + `get_fork_messages` / `clone`（`src/app/dialogs.rs:882`、`:911`、`src/app/actions.rs:84`、`:89`） | — | 已达标 |
| 会话 · 改名 | ✅ | `set_session_name` + `session_info_changed` 事件（`src/app/dialogs.rs:618`、`:661`、`src/app/mod.rs:399`） | — | 已达标 |
| 会话 · 工作区列表 / 搜索 / 排序 / 分组 | ✅ | 只读索引器 `src/session_index.rs::scan` 读 `<agentDir>/sessions/*/*.jsonl`，只解析会话头（`id`/`cwd`/`timestamp`）+ 最后一条 `session_info` 名称 + 消息数 + 首条用户文本；`src/model/workspaces.rs::build` 分组/排序/归档过滤/别名/手动顺序，`src/app/panes.rs::workspace_rows`/`session_row`/`search_row` 渲染，`src/app/actions.rs::workspace_groups`/`set_grouping`/`set_sort`/`set_archive_filter`/`toggle_collapsed`/`move_workspace`/`drop_session`/`add_workspace`/`rename_workspace_at`/`archive_session`/`copy_session_id`/`rename_session_at`/`save_workspace`，视图状态存 `%APPDATA%\pi-gpui\settings.json`（`src/model/prefs.rs`） | RPC 无会话枚举；官方文档的替代方式是 Extensions API（本任务禁止加载任何扩展） | 已达标：只读索引 + 纯视图状态，不写 pi 文件、不猜 cwd、不伪造 pi 能力 |
| 会话 · cwd 跟随会话 | ✅ | 会话头里的 `cwd` → `IndexedSession::cwd` → `session_cwd`；侧栏 `workdir_line` 显示启动目录，未知时显示 `unknown`；工作区分组本身就用这个 cwd（`src/model/workspaces.rs::key_of`），切换/新建/fork 后清空并重新匹配（`src/app/transport.rs`、`src/app/actions.rs::open_session`） | RPC 无 cwd 字段 | 已达标：绝不用启动目录冒充会话目录 |
| 会话 · 归档 / 取消归档 | ⚠️ 仅客户端 | 归档是**本客户端的视图状态**（`%APPDATA%\pi-gpui\settings.json` 的 `workspace.archived`），会话文件原样不动；`src/app/actions.rs::archive_session`、`src/model/workspaces.rs::set_archived`、`src/model/prefs.rs` | pi 1.7.0 没有会话归档能力（`grep -rin archiv pi/dist` 只命中 bug report 的 zip 归档）；无 RPC、无 settings 键 | 已达标（明确标注为客户端视图状态，不伪装成 pi 能力） |
| 会话 · 删除 | ❌ | — | 仅交互式：`/resume` 选择器删除（`pi/docs/sessions.md:34`；拒绝删当前会话、优先回收站，`pi/dist/modes/interactive/components/session-selector.js:344`、`:573`） | **不接**：自删文件即重复实现，保留在 TUI |
| 会话 · 导入（保留 id 与 cwd） | ❌ | — | 仅交互式 `/import`（`pi/docs/sessions.md:31`）或 SDK | **不接**：`switch_session` 语义不同，自建导入会造出第二套会话管理 |
| 会话 · JSONL 导出 | ❌ | 只接了 `export_html`（`src/app/dialogs.rs:676`、`:742`） | 仅交互式 `/export`（HTML 或 JSONL，`pi/docs/slash-commands.md:38`） | **不接**：自拼 JSONL 属重复实现 |
| 会话 · HTML 导出 | ✅ | RPC `export_html`（`src/app/dialogs.rs:742`、`src/app/transport.rs:800`） | — | 已达标 |
| 会话 · 树/条目浏览（只读） | ✅ | `get_tree` + `get_entries`（`src/app/transport.rs:463`、`:489`，`entry_appended` 实时追加）→ 主界面顶部 `对话 / 轨迹` 两个 Tab（`src/app/panes.rs::view_tabs`、`::trajectory`：时间桶泳道 / 分支 / 条目列表 / All·Turns·Tools 过滤） | — | 已达标（只读；`/tree` 命令与旧 Tree 对话框都已移除，轨迹是同一会话的另一个视图） |
| 会话 · 树跳转（回到更早条目继续/改写、触发分支摘要） | ❌ | 只有只读树，节点不可点 | Extensions API `ctx.navigateTree(targetId, {summarize,label})`（`pi/dist/core/extensions/types.d.ts:332`；已实测返回 `{cancelled:false}`） | **暂不接**：会改写会话结构，需先设计交互，且分支摘要无事件；等官方 RPC |
| 状态 · 会话状态同步（模型/思考/流式/压缩/消息数/待发数） | ✅ | `get_state` 为唯一真值，控件不回写本地值（`src/app/transport.rs:149`、`:786`、`src/app/actions.rs:352`） | — | 已达标：这是“不自己实现”的正面例子 |
| 状态 · 增量条目/会话信息/思考等级事件 | ✅ | `entry_appended`、`session_info_changed`、`thinking_level_changed`、`queue_update`（`src/app/transport.rs:167` 起分支） | — | 已达标 |
| 扩展 · UI 子协议（select/confirm/input/editor、notify、setStatus、setWidget、setTitle、编辑器文本） | ✅ | `extension_ui_request` → 原生对话框/状态区，答复 `extension_ui_response`（`src/app/transport.rs:265`、`:977`、`:1047`、`:1122`） | — | 已达标 |
| 扩展 · 错误可见性 | ✅ | `extension_error` 事件 + stderr 横幅（`src/app/transport.rs:167` 起分支、`src/app/transport.rs:291`） | — | 已达标 |
| 扩展 · 自定义 header/footer/custom screen 组件 | ❌ | — | 无（组件模型绑定 TUI，`pi/docs/tui.md`） | **不接**：Extension UI 的对话框/通知已覆盖等价需求 |
| 资源 · Skills / Commands 列表（名称·描述·来源·路径） | ✅ | `get_commands` 元数据；输入框上方的命令菜单（`src/model/prompt.rs`、`src/app/panes.rs::prompt_menu`）+ Settings 的 Skills 区 | — | 已达标（正文不读，见下行） |
| 交互 · 斜杠命令菜单（输入即筛，Enter 执行） | ✅ | 与 TUI 同位置的内联菜单：`model::query`/`model::filter`（`src/model/prompt.rs`）+ `panes::prompt_menu` + `actions::menu_default`/`accept_menu`/`run_prompt_entry`；内置命令映射客户端动作，pi 的命令仍以 `/<name>` 走 `prompt` | 官方 TUI 用 `pi-tui` 的斜杠补全（`pi/dist/modes/interactive/interactive-mode.js:2867`） | 已达标：菜单只列作用于对话的命令；`/new` 在侧栏 `+`、`/settings` 在侧栏左下、`/model` 与 `/thinking` 是输入框工具行的两个胶囊、`/login` `/logout` `/scoped-models` 留在 pi 的 TUI |
| 交互 · 输入框建议/菜单状态 | ✅ | 空提示时一排建议胶囊（`src/app/panes.rs::suggest_row` → `src/app/actions.rs::suggest_items/run_suggestion`），只取 pi 上报的状态：流式中 Stop、上下文 ≥60% 提 Compact、未信任才提 Trust、开关关闭才提 Auto-compaction/Auto-retry、有会话文件才提 Open a session；`/` 给命令、`@` 给文件（`src/app/panes.rs::prompt_menu`），均不发 RPC | — | 已达标（纯本地 UI + 已有 RPC 命令） |
| 交互 · `@` 文件提及（路径提示） | ✅ | `crate::file_index`（`src/file_index.rs`）只读列目录，同一内联菜单写回 `@path` 纯文本（pi 不解析，模型自行 `read`） | 官方 TUI 同样只插入 `@path` 文本（`pi-tui/dist/autocomplete.js:312`、`:366`）；`pi/docs/rpc.md:20` 只禁止 CLI 式 `@file` 参数，`prompt` 文本不受影响 | 已达标：客户端只提示路径，不读文件内容 |
| 资源 · 技能/命令正文查看 | ❌ | — | 无 RPC，且不提供资源正文读取入口（`pi/docs/rpc-commands.md:788` 只给 `path`） | **暂不支持**：不自读文件，等官方 `read_resource` 类接口 |
| 设置 · pi 配置只读展示（global + project，原始值） | ✅ | `src/pi_files.rs::load` 读 `<agentDir>/settings.json` 与 `<cwd>/.pi/settings.json`：`SettingsFile::rows` 文档键优先、未知键保留、值原样 JSON；设置对话框 `PI SETTINGS · GLOBAL` / `PI SETTINGS · PROJECT` 两区并列展示（`src/app/dialogs.rs::open_settings_dialog`，入口在侧栏左下）；不合并、不写回，项目区在未信任时标注「pi 仅在信任时应用」 | 无 RPC；官方无读取入口 | 已达标：展示来源与原文，不伪装运行时生效值 |
| 设置 · 自定义 provider（`models.json` 只读） | ✅ | `src/pi_files.rs::Provider` 只取 `providers.<name>.baseUrl` / `api` / `models[].id`（排序），`apiKey` 从不读取；对话框 `MODELS.JSON (READ-ONLY)` 区 | 无 RPC | 已达标：不读密钥 |
| 设置 · 编辑 | ❌ | — | 仅交互式 `/settings` 与 `pi config`（TUI 选择器，`pi/docs/cli.md:269`）；扩展中的 `pi.getSettings()` 只读 | **不接**：写入会造出第二套配置逻辑，保留在 TUI |
| 信任 · 项目信任判定（三态） | ✅ | `src/pi_files.rs::trust_in` 只读 `<agentDir>/trust.json`：逐级向上找最近条目，`true`/`false`/`null`/缺记录/坏文件分别映射为 trusted / not trusted / unknown（含原因）；对话框 `PROJECT TRUST (READ-ONLY)` 展示判定、store 路径、受影响资源（`resources()`），并说明 `--approve` 只是本次启动 | 无 RPC；官方信任库见 `pi/dist/core/trust-manager.js` | 已达标：不写、不批准、不把未知当已信任 |
| 信任 · 持久化写入 | ❌ | — | 仅 `/trust` 或启动参数 `-a/--approve`、`-na/--no-approve`（`pi/docs/security.md:27-35`） | **不接**：不写信任库 |
| 认证 · 状态查询 | ❌ | — | CLI `pi auth check --provider <p> --json`（`pi/docs/cli.md:321-336`） | **本轮不接**：需另起官方 CLI，与四项基础能力无关 |
| 认证 · 登录 / 登出 | ❌ | — | CLI `pi auth login` / `pi auth logout <provider>`，需交互终端（`--api-key`、`--no-browser`，`pi/docs/cli.md:321-341`） | **不接**：长连接内无法完成交互流程 |
| MCP · 服务器列表与连接状态 | ❌ | — | CLI `pi mcp list --json`（`pi/docs/cli.md:352`）或扩展 `pi.getMcpServers()` | **本轮不接**：需额外进程或扩展 |
| MCP · 已注册配置 | ❌ | — | 扩展 `pi.getMcpServers()`（本任务禁止加载扩展） | **本轮不接**：只随信任状态提示项目 `mcp.json` 是否存在 |
| MCP · 增删 / OAuth / exposure | ❌ | — | CLI `pi mcp add` / `remove` / `login` / `logout`，或 TUI `/mcp`（`pi/docs/mcp.md:86-103`） | **不接**：OAuth 需交互，写配置属第二套管理 |
| 运行环境 · Pi 版本 | ✅ | 一次 `pi --version`（官方只读 CLI，`src/pi_files.rs::load_async` 经 `src/rpc.rs::run_once`），对话框 `Pi version` 行 | CLI `pi --version`（`pi/docs/cli.md:249`） | 已达标：每次连接一次，不轮询 |
| 运行环境 · packages 列表 | ❌ | — | `pi list`（纯文本，无 JSON）或扩展 `pi.getSettings().packages` | **本轮不接**：无机器可读的官方入口 |
| 运行环境 · packages 安装 / 更新 | ❌ | — | `pi install` / `remove` / `update`（`pi/docs/cli.md:254-299`） | **不接**：写用户配置 + 自更新风险 |
| 运行环境 · 累计修改文件统计 | ❌ | — | 无字段 | **不接**：可由工具卡片自行推导，非核心 |
| 运维 · `/share`、`/bug` | ❌ | — | 仅交互式 TUI（`pi/docs/slash-commands.md:39`、`:43`） | **不接**：非核心 |
| 运维 · 主题、快捷键 | ✅ | 本地（主题切换与 GPUI 键位，`src/app/dialogs.rs:136` 的主题按钮、`src/app/mod.rs` 的按键绑定） | 官方 `pi/docs/themes.md`、`pi/docs/keybindings.md` 只描述 TUI | 已达标：桌面端本地实现属客户端职责 |
| 运维 · `/reload`、`/changelog`、`/scoped-models`、`/llama` | ❌ | — | 仅 TUI（`pi/docs/slash-commands.md:48-49`） | **不接**：进程内/交互式，不做复刻 |
