# Pi 能力 ↔ GPUI 实现总表

- 基准：Pi Agent **1.7.0**（`C:/Users/Liuzifeng/.pi/agent/install/releases/1.7.0/…/pi-coding-agent`）+ 本仓库 `master @ a05a216`（含未提交的压缩暂存 + 桥扩展接入改动）。
- 桥扩展 `extensions/pi-gpui-bridge.ts` 由本客户端内置（`src/bridge.rs` 用 `include_str!` 编译进二进制），默认写到 `%APPDATA%\pi-gpui\` 并以 `-e` 传给 pi；About 面板可显式安装到 `~/.pi/agent/extensions/`（供终端 pi 共用，可移除）。所有回传都走 pi 的扩展 UI 子协议 `notify`，前缀 `pi-gpui:json:`，本客户端只解析、不猜。
- 判断口径沿用 `docs/rpc-capability-gap-audit.md`：**Pi 是唯一 Runtime；优先 RPC；RPC 没有就走官方 Extensions API / CLI / Extension UI / SDK；都没有才记为暂不支持，不自行实现。**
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
| 模型 · 选择、切换、循环、计价/上下文展示 | ✅ | `get_available_models` + `set_model` + `cycle_model`（`src/app/dialogs.rs:300`、`:375`、`src/app/actions.rs:52`） | — | 已达标 |
| 模型 · 思考等级选择、循环 | ✅ | `get_available_thinking_levels` + `set_thinking_level` + `cycle_thinking_level`（`src/app/dialogs.rs:402`、`:447`、`src/app/actions.rs:56`） | — | 已达标 |
| 上下文 · 手动压缩（可带指令） | ✅ | RPC `compact`（`src/app/dialogs.rs:460`、`:497`、`src/app/panes.rs:449`） | — | 已达标 |
| 上下文 · 自动压缩开关与进度 | ✅ | `set_auto_compaction`（`src/app/panes.rs:878`）+ `compaction_start/end` 事件驱动指示器与备注（`src/app/transport.rs:359`） | — | 已达标 |
| 上下文 · token/成本/上下文占用 | ✅ | `get_session_stats` + 消息级 `usage`（`src/app/transport.rs:56`、`src/app/dialogs.rs:13`） | — | 已达标 |
| 队列 · steering/follow-up 模式切换 | ✅ | `set_steering_mode`/`set_follow_up_mode`，值以 `get_state` 回读为准（`src/app/actions.rs:352`、`:367`、`src/app/transport.rs:777`） | — | 已达标 |
| 会话 · 新建（空白或按父会话分叉） | ✅ | `new_session`（可带 `parentSession`）（`src/app/dialogs.rs:758`、`:799`、`src/app/actions.rs:34`） | — | 已达标 |
| 会话 · 按路径切换 | ✅ | `switch_session`（`src/app/dialogs.rs:833`、`src/app/actions.rs:374`） | — | 已达标（无列表，只能手输路径） |
| 会话 · fork / clone | ✅ | `fork` + `get_fork_messages` / `clone`（`src/app/dialogs.rs:882`、`:911`、`src/app/actions.rs:84`、`:89`） | — | 已达标 |
| 会话 · 改名 | ✅ | `set_session_name` + `session_info_changed` 事件（`src/app/dialogs.rs:618`、`:661`、`src/app/mod.rs:399`） | — | 已达标 |
| 会话 · 列表 / 搜索 / 排序 / 最近会话 | ✅ | 桥扩展 `pi-gpui:sessions` → `SessionManager.listAll(getSessionDir())` 按 `modified` 倒序取前 80 条，经 `notify` 回传（`extensions/pi-gpui-bridge.ts`）；客户端 `apply_bridge_payload` 收下（`src/app/actions.rs:440`），侧栏渲染 + 过滤框（`src/app/panes.rs:196`、`:374`），点击发 `switch_session` | Extensions API：`SessionManager.list(cwd, sessionDir?)` / `listAll()`（`pi/dist/core/session-manager.d.ts:415`、`:420-421`） | 已达标：列表来自 pi，客户端只排序与展示 |
| 会话 · 当前 cwd 跟随会话 | ✅ | 同一回传里的 `cwd` 覆盖 `self.cwd`（`src/app/actions.rs:440`）；切换 / 新建 / fork 成功后主动重问（`src/app/transport.rs:770`） | Extensions API `ctx.sessionManager.getCwd()`（`pi/dist/core/session-manager.d.ts:178`、`:250`） | 已达标 |
| 会话 · 删除 | ❌ | — | 仅交互式：`/resume` 选择器删除（`pi/docs/sessions.md:34`；拒绝删当前会话、优先回收站，`pi/dist/modes/interactive/components/session-selector.js:344`、`:573`） | **不接**：自删文件即重复实现，保留在 TUI |
| 会话 · 导入（保留 id 与 cwd） | ❌ | — | 仅交互式 `/import`（`pi/docs/sessions.md:31`）或 SDK | **不接**：`switch_session` 语义不同，自建导入会造出第二套会话管理 |
| 会话 · JSONL 导出 | ❌ | 只接了 `export_html`（`src/app/dialogs.rs:676`、`:742`） | 仅交互式 `/export`（HTML 或 JSONL，`pi/docs/slash-commands.md:38`） | **不接**：自拼 JSONL 属重复实现 |
| 会话 · HTML 导出 | ✅ | RPC `export_html`（`src/app/dialogs.rs:742`、`src/app/transport.rs:800`） | — | 已达标 |
| 会话 · 树/条目浏览（只读） | ✅ | `get_tree` + `get_entries`（`src/app/transport.rs:463`、`:489`、`src/app/panes.rs:929`） | — | 已达标（只读） |
| 会话 · 树跳转（回到更早条目继续/改写、触发分支摘要） | ❌ | 只有只读树，节点不可点 | Extensions API `ctx.navigateTree(targetId, {summarize,label})`（`pi/dist/core/extensions/types.d.ts:332`；已实测返回 `{cancelled:false}`） | **暂不接**：会改写会话结构，需先设计交互，且分支摘要无事件；等官方 RPC |
| 状态 · 会话状态同步（模型/思考/流式/压缩/消息数/待发数） | ✅ | `get_state` 为唯一真值，控件不回写本地值（`src/app/transport.rs:149`、`:786`、`src/app/actions.rs:352`） | — | 已达标：这是“不自己实现”的正面例子 |
| 状态 · 增量条目/会话信息/思考等级事件 | ✅ | `entry_appended`、`session_info_changed`、`thinking_level_changed`、`queue_update`（`src/app/transport.rs:167` 起分支） | — | 已达标 |
| 扩展 · UI 子协议（select/confirm/input/editor、notify、setStatus、setWidget、setTitle、编辑器文本） | ✅ | `extension_ui_request` → 原生对话框/状态区，答复 `extension_ui_response`（`src/app/transport.rs:265`、`:977`、`:1047`、`:1122`） | — | 已达标 |
| 扩展 · 错误可见性 | ✅ | `extension_error` 事件 + stderr 横幅（`src/app/transport.rs:167` 起分支、`src/app/transport.rs:291`） | — | 已达标 |
| 扩展 · 自定义 header/footer/custom screen 组件 | ❌ | — | 无（组件模型绑定 TUI，`pi/docs/tui.md`） | **不接**：Extension UI 的对话框/通知已覆盖等价需求 |
| 资源 · Skills / Commands 列表（名称·描述·来源·路径） | ✅ | `get_commands` 元数据，About 面板展示（`src/app/transport.rs:154`、`src/app/dialogs.rs:136`） | — | 已达标（正文不读，见下行） |
| 资源 · 技能/命令正文查看 | ❌ | — | 无 RPC，且不提供资源正文读取入口（`pi/docs/rpc-commands.md:788` 只给 `path`） | **暂不支持**：不自读文件，等官方 `read_resource` 类接口 |
| 设置 · 只读当前生效值（本机 7 键） | ✅ | 桥扩展 `pi-gpui:env` → `pi.getSettings()`，About 面板 `SETTINGS (n)` 区逐键展示（`src/app/dialogs.rs:356`） | Extensions API `pi.getSettings()`（合并后生效值，受项目信任影响） | 已达标：只读，不写 settings |
| 设置 · 编辑 / `pi config` 资源开关 | ❌ | — | 仅 TUI `/settings`（`pi/docs/slash-commands.md:11`）；`pi config` 是 TUI 选择器且只覆盖 package 资源（`pi/docs/cli.md:269`） | **不接**：自写 settings 即第二套配置系统 |
| 信任 · 项目信任判定 | ✅ | 桥扩展 `pi-gpui:env` → `ctx.isProjectTrusted()`，About 面板 `Project trusted` 行（`src/app/dialogs.rs:231`），未回传时显示 `not reported` | Extensions API `ctx.isProjectTrusted()`（`pi/dist/core/extensions/types.d.ts:263`） | 已达标：只读判定 |
| 信任 · 持久化写入 | ❌ | — | 仅 `/trust` 或启动参数 `-a/--approve`、`-na/--no-approve`（`pi/docs/security.md:27-35`） | **不接**：不写信任库 |
| 认证 · 状态查询 | ✅ | 客户端对去重后的 provider 逐个跑 `pi auth check --provider <p> --json`（`src/cli.rs:19`、`src/rpc.rs:448`），解析在 `src/model/cli.rs:116`，About 面板 `CREDENTIALS (n)` 区（`src/app/dialogs.rs:322`） | CLI `pi auth check --provider <p> --json`（`pi/docs/cli.md:321-336`） | 已达标：只读探测，不回传密钥 |
| 认证 · 登录 / 登出 | ❌ | — | CLI `pi auth login` / `pi auth logout <provider>`，需交互终端（`--api-key`、`--no-browser`，`pi/docs/cli.md:321-341`） | **不接**：长连接内无法完成交互流程 |
| MCP · 服务器列表与连接状态 | ✅ | CLI `pi mcp list --json` → `parse_mcp`（`src/model/cli.rs:103`），About 面板 `MCP SERVERS (n)` 优先显示连接状态（`src/app/dialogs.rs:286`） | CLI `pi mcp list --json`（`pi/docs/cli.md:352`） | 已达标：状态只来自 CLI |
| MCP · 已注册配置 | ✅ | 桥扩展 `pi-gpui:env` → `pi.getMcpServers()`；CLI 未报时兜底显示 `registered · <transport>`（`src/app/dialogs.rs:286`） | Extensions API `pi.getMcpServers()`（只给已注册项，无 `state`/`tools`） | 已达标：仅在 CLI 无数据时兜底 |
| MCP · 增删 / OAuth / exposure | ❌ | — | CLI `pi mcp add` / `remove` / `login` / `logout`，或 TUI `/mcp`（`pi/docs/mcp.md:86-103`） | **不接**：OAuth 需交互，写配置属第二套管理 |
| 运行环境 · Pi 版本 | ✅ | CLI `pi --version` → `parse_version`（`src/model/cli.rs:93`），About 面板 `Pi version` 行（`src/app/dialogs.rs:224`） | CLI `pi --version`（`pi/docs/cli.md:249`） | 已达标：只在连接 / 手动刷新时探测，不轮询 |
| 运行环境 · packages 列表 | ✅ | 桥扩展 `pi-gpui:env` → `pi.getSettings().packages`，About 面板 `Packages` 行（`src/app/dialogs.rs:224` 区段）；不解析 `pi list` 纯文本 | `pi list` 或 `pi.getSettings().packages`（已实测 4 项） | 已达标：只列 source |
| 运行环境 · packages 安装 / 更新 | ❌ | — | `pi install` / `remove` / `update`（`pi/docs/cli.md:254-299`） | **不接**：写用户配置 + 自更新风险 |
| 运行环境 · 桥扩展安装 / 移除 | ✅ | 客户内置扩展副本（`src/bridge.rs`），默认 `-e` 私有副本；About 面板按钮安装到 / 移除自 `~/.pi/agent/extensions/`（`src/app/dialogs.rs:440`、`:457`；`UiAction::InstallBridge`/`RemoveBridge` → `src/app/actions.rs:494`、`:508`）；文件头带版本戳，非本客户端写的文件拒绝删除 | `pi/docs/extensions.md:11`（正式位置 `~/.pi/agent/extensions/`） | 默认不写用户配置，全局安装是显式选择 |
| 运行环境 · 累计修改文件统计 | ❌ | — | 无字段 | **不接**：可由工具卡片自行推导，非核心 |
| 运维 · `/share`、`/bug` | ❌ | — | 仅交互式 TUI（`pi/docs/slash-commands.md:39`、`:43`） | **不接**：非核心 |
| 运维 · 主题、快捷键 | ✅ | 本地（主题切换与 GPUI 键位，`src/app/dialogs.rs:136` 的主题按钮、`src/app/mod.rs` 的按键绑定） | 官方 `pi/docs/themes.md`、`pi/docs/keybindings.md` 只描述 TUI | 已达标：桌面端本地实现属客户端职责 |
| 运维 · `/reload`、`/changelog`、`/scoped-models`、`/llama` | ❌ | — | 仅 TUI（`pi/docs/slash-commands.md:48-49`） | **不接**：进程内/交互式，不做复刻 |
