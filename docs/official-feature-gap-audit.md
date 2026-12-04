# Pi Agent 官方功能差异审计（pi-gpui vs. Pi Agent 1.7.0）

审计日期：2026-12-04
审计对象：`E:/dsh_workspace/pi-gpui`（GPUI Kit 0.12 桌面客户端）
对照基准：Pi Agent **1.7.0**，安装路径
`C:/Users/Liuzifeng/.pi/agent/install/releases/1.7.0/node_modules/@earendil-works/pi-coding-agent`
（下文简写为 `pi/`，如 `pi/docs/slash-commands.md:11`）

---

## 1. 审计基准与方法

| 项目 | 说明 |
|---|---|
| 官方版本 | 1.7.0（`npm view` 的 `latest` 与已安装版本一致） |
| 官方依据 | `pi/docs/*.md`、`pi/dist/modes/rpc/rpc-mode.js`、`pi/dist/core/extensions/types.d.ts`、`pi/dist/core/trust-manager.js`、`pi/dist/modes/interactive/*` |
| 客户端依据 | 当前仓库实际代码，逐条 `grep`/读源定位，不使用功能名推测 |
| 判定口径 | 只有“官方存在该交互能力”且“对应用户可见入口”才计入差异；Pi 内部自动完成的（技能加载、包加载、MCP 连接、重试、压缩）不列为缺失 |
| 状态取值 | 完整支持 / 部分支持 / 未支持 / RPC 不提供 / TUI 专属 / 无需适配 |
| 平台边界 | 仅 Windows 实机验证；macOS / Linux 代码路径已实现但未验证 |

审计覆盖的官方交互面共 5 类：CLI 与进程、Extension UI、终端交互、Skills/Packages/Extensions、其他桌面交互。
RPC 命令集合（33 条）已在 `docs/rpc-coverage-audit.md` 审计完毕，本文件**不重复**把 RPC 已覆盖项列为缺失，只标注它们对应的 GPUI 入口。

---

## 2. 结论摘要

1. **RPC 可达的能力已基本全覆盖**：会话、模型、思考等级、压缩、导出、树/条目、扩展 UI 对话框、状态栏与 widget 均有 GPUI 入口。
2. **真正的缺口集中在三类**：
   - RPC 协议**不提供**的桌面交互（自定义组件 UI、页眉/页脚、树跳转、会话删除、设置编辑器、主题、快捷键配置）；
   - **纯终端交互**在 GPUI 中尚无等价物（转录搜索、历史跳转、外部编辑器、输入自动补全、拖拽文件）；
   - 少量**客户端侧未做**的桌面能力（原生文件选择、系统通知、非 Windows 剪贴板图片、git 分支、信任写入）。
3. 上述缺口里，**值得进入下一阶段**的只有 6 项（见 §4.5），其余要么被 Pi 自动处理，要么受 RPC 限制无法实现，要么收益极低。

---

## 3. 分域审计

### 3.1 CLI 与进程交互

| # | 能力 | 官方位置 | 当前 GPUI 位置 | 状态 | 非 RPC 桌面能力 | 值得适配 | 缺失原因 / 官方限制 | 最小实现方案 |
|---|---|---|---|---|---|---|---|---|
| 1.1 | 启动参数（`--pi`、`-c`、`--session`、`--approve`） | `pi/docs/cli.md:80-113,225-253` | `src/main.rs:26-100`、`src/rpc.rs:38-100`、`src/rpc.rs:432-468` | 完整支持 | 是 | 已做 | — | — |
| 1.2 | 其余启动参数（`--tools`、`--models`、`--thinking`、`-n/--name`、`--agent-dir`、`--no-session`、`-e/--extension`、`--no-approve`、`--offline`、`--system-prompt`、`--no-skills` 等） | `pi/docs/cli.md:57-79,115-160,190-253` | `src/rpc.rs:48`（`extra_args` 字段）、`src/rpc.rs:71-90`（`args()` 会拼接） | 未支持 | 是 | **是** | 字段已存在但无任何地方填充；用户只能用 Pi 默认值 | 增加可重复的 `--pi-arg <arg>`（原样透传到 `extra_args`），再加 `--tools`、`--agent-dir`、`-n/--name`、`--no-approve` 四个高频显式开关；仅改 `src/main.rs` 解析与 `LaunchConfig` 字段 |
| 1.3 | 进程生命周期（启动、退出、崩溃、重连） | `pi/docs/rpc.md`（进程列为 transport 边界） | `src/rpc.rs:170-349`（spawn/读者线程/Drop 关闭）、`src/app/transport.rs:150-330`（`Exited`/`TransportError` → banner）、`src/app/transport.rs:75-98`（Reconnect） | 完整支持 | 是 | 已做 | 重连会新建进程（新会话），不会自动恢复原会话 | 若要恢复会话，重连时追加 `--session <当前 sessionFile>`（`launch` 已保留在 `PiClient`） |
| 1.4 | TUI 专属启动：`-r/--resume`、`--tui-mode` | `pi/docs/cli.md:83-90`、`pi/docs/cli.md:233-235` | `src/main.rs:21-24,92-95`、`src/rpc.rs:470-500` | TUI 专属 | 是 | 否 | `--resume` 在 RPC 模式下打开的是 TUI 选择器（实机验证：输出终端转义序列、无 RPC 记录）；`--tui-mode` 只影响 TUI 渲染 | 已显式拒绝 `--resume` 并提示改用 `--session`；无需进一步适配 |
| 1.5 | 打印 / JSON 模式（`-p`、`--mode text \| json`） | `pi/docs/cli.md:30-51` | — | 无需适配 | 否 | 否 | 桌面客户端本身就是交互式宿主，不需要导出式模式 | — |
| 1.6 | 项目信任（`-a/--approve`、`-na/--no-approve`、`trust.json`、`defaultProjectTrust`） | `pi/docs/security.md:59-83`、`pi/dist/core/trust-manager.js:180` | `src/main.rs:105-121`、`src/rpc.rs:432-468` | 部分支持 | 是 | **是** | 只提供一键 `--approve-project`（→`--approve`）；没有“本次拒绝”（`--no-approve`）、没有把决定写回 `trust.json`、也没有展示 `defaultProjectTrust` 的生效结果 | 新增 `--no-approve-project` 开关；`About/Session` 面板显示 trust.json 的最近决定并提供“记住/撤销信任”按钮（读写 `~/.pi/agent/trust.json`，格式为 `{canonical_path: bool}`，见 trust-manager.js:20-40） |
| 1.7 | `pi --export <input> [output]`（导出任意会话文件） | `pi/docs/cli.md:51` | `src/app/dialogs.rs:750-830`（仅当前会话的 `export_html`） | 部分支持 | 是 | 否（低价值） | RPC 的 `export_html` 只导出当前会话，无法指定其它 jsonl | 如确有需求，用 `bash` 工具调用官方 CLI 即可，不必新增 UI |
| 1.8 | 环境变量（`PI_CODING_AGENT_DIR`、`PI_CODING_AGENT_SESSION_DIR`、`PI_OFFLINE`、`PI_SKIP_VERSION_CHECK` 等） | `pi/docs/environment-variables.md:81-87` | `src/rpc.rs:432-468`（仅设 `NO_COLOR`/`FORCE_COLOR`，其余继承父进程）、`src/model/meta.rs`（读取 `PI_CODING_AGENT_DIR`） | 部分支持 | 是 | 是 | 无 UI/开关设置这些变量；依赖用户从 shell 启动 | 增加 `--env KEY=VALUE`（可重复）注入子进程，并在 About 面板展示当前生效的 agent/session 目录 |

### 3.2 Extension UI（`ctx.ui.*`）

官方接口全集见 `pi/dist/core/extensions/types.d.ts:86-225`；RPC 侧实现见 `pi/dist/modes/rpc/rpc-mode.js:95-235`（未实现的方法在那里是显式 no-op / 返回空值）。

| # | 能力 | 官方位置 | 当前 GPUI 位置 | 状态 | 非 RPC 桌面能力 | 值得适配 | 缺失原因 / 官方限制 | 最小实现方案 |
|---|---|---|---|---|---|---|---|---|
| 2.1 | `select` | types.d.ts:87 | `src/app/transport.rs:715-930`（`extension_ui_request` 分支） | 完整支持 | 是 | 已做 | — | — |
| 2.2 | `confirm` | types.d.ts:89 | 同上 | 完整支持 | 是 | 已做 | — | — |
| 2.3 | `input` | types.d.ts:91 | 同上（首帧自动聚焦） | 完整支持 | 是 | 已做 | — | — |
| 2.4 | `editor`（多行） | types.d.ts:157 | 同上 `"input" \| "editor"` 分支 | 完整支持 | 是 | 已做 | 预填时光标在行首（RPC 无光标参数） | 可保留现状；如需，提交后再统一 `set_cursor_position` 到末尾 |
| 2.5 | `notify`（info/warning/error） | types.d.ts:92 | `src/app/transport.rs:715-790` → banner | 完整支持 | 是 | 已做 | — | — |
| 2.6 | `setStatus` | types.d.ts:99 | `src/app/transport.rs`（`status_entries`）、`src/app/panes.rs:1254-1300` | 完整支持 | 是 | 已做 | — | — |
| 2.7 | `setWidget`（字符串数组 + placement） | types.d.ts:118-120 | `src/app/transport.rs`、`src/app/panes.rs:639-660,436-470` | 完整支持 | 是 | 已做 | — | — |
| 2.8 | `setWidget`（组件工厂） | types.d.ts:121-125 | — | RPC 不提供 | 是 | 否 | `rpc-mode.js:129-139`：非数组内容被丢弃，注释明确 “Component factories are not supported in RPC mode” | 无（协议层缺失） |
| 2.9 | `setTitle` | types.d.ts:145 | `src/app/transport.rs` → `window.set_window_title` | 完整支持 | 是 | 已做 | — | — |
| 2.10 | `set_editor_text` / `pasteToEditor` | types.d.ts:148-153 | `src/app/transport.rs`（写入 composer） | 完整支持 | 是 | 已做 | RPC 的 `pasteToEditor` 直接降级为 `setEditorText`（rpc-mode.js:161-166），因此没有独立的“粘贴折叠”语义 | 无需改 |
| 2.11 | `getEditorText` | types.d.ts:155 | — | RPC 不提供 | 是 | 否 | `rpc-mode.js:174-179`：同步方法无法等待 RPC 往返，固定返回 `""` | 无（协议层缺失） |
| 2.12 | `custom()`（自定义组件/覆盖层） | types.d.ts:150-175 | — | RPC 不提供 | 是 | 否 | `rpc-mode.js:147-150`：RPC 模式直接 `return undefined` | 无（协议层缺失） |
| 2.13 | `setFooter` / `setHeader` | types.d.ts:127-144 | — | RPC 不提供 | 是 | 否 | `rpc-mode.js:142-146` 两个方法为空实现 | 无（协议层缺失） |
| 2.14 | `setWorkingMessage` / `setWorkingVisible` / `setWorkingIndicator` | types.d.ts:101-116 | `src/app/panes.rs:1254-1271`（自有状态文案） | RPC 不提供 | 否 | 否 | `rpc-mode.js:116-125` 全为空实现；Pi 认为 RPC 宿主自行决定加载态 | 客户端已有等价展示，不需要接收扩展配置 |
| 2.15 | `setHiddenThinkingLabel` | types.d.ts:117 | `src/app/cards.rs`（固定 “Thought”） | RPC 不提供 | 否 | 否 | `rpc-mode.js:125-127` 空实现 | 无 |
| 2.16 | `getToolsExpanded` / `setToolsExpanded` | types.d.ts:220-225 | `src/app/cards.rs`（逐卡片展开按钮） | RPC 不提供 | 否 | 否 | `rpc-mode.js:226-233` 固定 false / 空实现 | 客户端已有逐卡片控制 |
| 2.17 | `onTerminalInput`（原始按键流） | types.d.ts:94 | — | RPC 不提供 | 是 | 否 | `rpc-mode.js:102-106`：RPC 模式无终端输入流 | 无（协议层缺失） |
| 2.18 | `addAutocompleteProvider` | types.d.ts:159 | — | RPC 不提供 | 是 | 否 | `rpc-mode.js:199-201` 空实现 | 无 |
| 2.19 | `setEditorComponent` / `getEditorComponent` | types.d.ts:200-205 | — | RPC 不提供 | 是 | 否 | `rpc-mode.js:202-210` 空实现 / 返回 undefined | 无（等同 vim 编辑器这类 TUI 组件） |
| 2.20 | `theme` / `getAllThemes` / `getTheme` / `setTheme` | types.d.ts:206-219 | `src/app/actions.rs:105-125`（仅 gpui-kit 明暗切换） | RPC 不提供 | 是 | 否 | `rpc-mode.js:212-221`：`getAllThemes` 返回 `[]`，`setTheme` 返回 `"Theme switching not supported in RPC mode"` | 主题属于宿主外观，扩展无法跨协议控制；GPUI 侧可独立支持 pi 主题文件（见 5.9） |
| 2.21 | 超时 / 取消 / 异步响应 | `pi/docs/rpc-extension-ui.md`、`pi/dist/modes/rpc/rpc-mode.js:52-84` | `src/app/transport.rs:715-930`、`src/app/mod.rs:193-232`、`src/model/policy.rs`（`ExtRequestTable`） | 完整支持 | 是 | 已做 | Pi 超时后不再发事件、忘记 request id；客户端已做到“超时关闭对话框 + 不再发送迟到响应” | — |

### 3.3 终端交互能力

| # | 能力 | 官方位置 | 当前 GPUI 位置 | 状态 | 非 RPC 桌面能力 | 值得适配 | 缺失原因 / 官方限制 | 最小实现方案 |
|---|---|---|---|---|---|---|---|---|
| 3.1 | 应用级快捷键（新建、刷新、侧栏、检查器、主题、模型循环、粘贴图片） | `pi/docs/keybindings.md:121-170` | `src/app/mod.rs:251-285`（`cx.bind_keys`：`escape`、`ctrl-n/r/b/j/t`、`ctrl-shift-m`、`ctrl-shift-v`） | 部分支持 | 是 | 部分 | 键盘映射写死在代码里，不支持 `keybindings.json`；缺少 `ctrl-l`（模型选择）、`ctrl-o`（展开工具）、`ctrl-x`（复制消息）、`ctrl-g`（外部编辑器） | 增补 3~4 个高频绑定（`ctrl-l`、`ctrl-o`、`ctrl-x`）即可；读 `keybindings.json` 收益低（GPUI 与终端键名语义不同） |
| 3.2 | 输入编辑（多行、撤销、粘贴、选择） | 终端编辑器行为（`keybindings.md:29-100`） | gpui-base `TextareaState`（`src/app/panes.rs:436-560`） | 完整支持 | 是 | 已做 | 无 vi 模式（属 TUI 专属扩展点） | — |
| 3.3 | 输入历史回溯（`up`/`down` 浏览历史提示） | `keybindings.md:59-62` | — | 未支持 | 是 | **是** | GPUI 多行输入把方向键用于光标移动，没有历史栈 | 在 `submit` 成功时把文本推入 `Vec<String>`，`alt+up/alt+down` 绑定到“取上/下一条”并在 composer 中替换；状态放 `PiApp` |
| 3.4 | 自动补全（`@file`、`/命令`、路径） | `pi/docs/slash-commands.md:3-5`、`keybindings.md`（slash 菜单） | `src/app/panes.rs:192-420`（侧栏命令列表，点击插入） | 部分支持 | 是 | **是** | 没有行内补全/高亮；侧栏列表需要手动找 | 监听 composer 文本以 `/` 开头时弹出 `Popover`/候选列表过滤 `self.commands`，`Tab/Enter` 插入命令名；文件补全可后续做 |
| 3.5 | 焦点管理（对话框、模态、恢复） | 终端焦点模型 | `src/app/mod.rs:235-260`（首帧聚焦 composer）、`src/app/dialogs.rs`（对话框首帧聚焦）、`src/app/transport.rs:99-120`（模态下的 Escape 语义） | 完整支持 | 是 | 已做 | — | — |
| 3.6 | 转录搜索（`ctrl+shift+f`、上/下一个匹配） | `keybindings.md:113-116` | — | 未支持 | 是 | **是** | GPUI 的 `MessageScroller` 没有内建搜索能力 | 用 `conv.rows()` 做文本匹配 → 得到消息索引 → `scroller.scroll_to_item(ix)`；输入框复用 `InputState`，`Enter`/`shift+Enter` 跳转 |
| 3.7 | 历史消息跳转（上一个/下一个提示） | `keybindings.md:111-112` | — | 未支持 | 是 | 否（低价值） | 同上，需要索引与滚动定位 | 与 3.6 共用“消息索引”能力后可顺带实现 |
| 3.8 | 工具输出展开/折叠（全局 `ctrl+o`） | `keybindings.md:164` | `src/app/cards.rs`（逐卡片折叠） | 部分支持 | 是 | 否 | 没有全局折叠开关；逐卡片已可读 | 若需要：`conv.expanded` 增加一个“全部工具”键，`ctrl+o` 批量写入 |
| 3.9 | 思考块展开/折叠（`ctrl+t`） | `keybindings.md:158` | `src/app/cards.rs`（逐块折叠） | 部分支持 | 是 | 否 | 同上；且 `ctrl+t` 已被主题切换占用 | 可复用 `ctrl-shift-t` |
| 3.10 | 复制消息（`ctrl+x` / 选区复制） | `keybindings.md:165` | `src/app/cards.rs:130-145`（每条消息复制按钮）、`src/app/panes.rs`（Copy last reply） | 部分支持 | 是 | 否 | 没有“复制当前选区”语义（GPUI 选区本身支持 `ctrl+c`） | — |
| 3.11 | 外部编辑器（`ctrl+g` → `$VISUAL/$EDITOR`） | `keybindings.md:128`、`pi/dist/modes/interactive/external-editor.js` | — | 未支持 | 是 | 否 | GPUI 无终端；但可用“临时文件 + 系统默认程序”实现 | 写临时文件 → `platform::open_path` 打开 → 轮询/返回时读回；优先级低（桌面有原生编辑框） |
| 3.12 | 状态栏 / 页脚信息（模型、思考、上下文、成本、git 分支、扩展状态） | `pi/docs/keybindings.md`（footer）、`types.d.ts:127-144`（FooterDataProvider） | `src/app/panes.rs:1254-1320`（状态、消息数、扩展状态、排队数、in/out token、provider） | 部分支持 | 是 | 部分 | 缺 git 分支、成本、上下文百分比（上下文在检查器里） | 把 `stats.cost`、`stats.context_percent` 加进状态栏；git 分支用 `git rev-parse --abbrev-ref HEAD` 定期刷新（`std::process`） |
| 3.13 | 通知 / 提示（终端 bell、OSC 7501 程序状态） | `pi/docs/*`（终端协议）、`types.d.ts:150-175`（`blocked`） | `src/app/panes.rs`（banner + 状态栏） | 无需适配 | 否 | 否 | 终端专属协议，GPUI 有窗口内提示 | 可选：任务完成时发系统通知（见 5.10） |
| 3.14 | 全屏 / alt-screen、鼠标选择、copy mode | `keybindings.md:105-119` | GPUI 原生窗口与文本选择 | 无需适配 | 否 | 否 | 终端渲染概念 | — |
| 3.15 | 主题选择（pi 主题文件、`/theme`） | `pi/docs/themes.md` | `src/app/actions.rs:105-125`（gpui-kit Light/Dark） | 部分支持 | 是 | 否（低价值） | pi 主题是终端 256 色语义，不能直接映射到 gpui-kit 语义 token | 可提供 2~4 个内置 gpui 主题；读取 pi 主题文件意义不大 |
| 3.16 | `!command` 一次性 shell（不进上下文可选） | `pi/docs/shell-aliases.md:10-15`、`pi/docs/keybindings.md` | `src/app/actions.rs:139-149`（`!` 前缀 → `run_bash(.., exclude=false)`）、`src/app/dialogs.rs:611-638`（Bash 对话框，`excludeFromContext:true`） | 部分支持 | 是 | 否 | `!` 可用；`!!`（排除上下文）未解析，会把它当成命令文本 | `submit` 中先匹配 `!!` → `run_bash(exclude=true)`，再匹配 `!`（2 行改动） |

### 3.4 Skills / Packages / Extensions

| # | 能力 | 官方位置 | 当前 GPUI 位置 | 状态 | 非 RPC 桌面能力 | 值得适配 | 缺失原因 / 官方限制 | 最小实现方案 |
|---|---|---|---|---|---|---|---|---|
| 4.1 | Skills 发现与加载（用户级/项目级、`PI_CODING_AGENT_DIR`） | `pi/docs/skills.md:61`、`pi/docs/configuration.md:22-35` | `src/model/runtime.rs:44-120`（`scan_skills`，项目 `.pi/skills`、`.agents/skills` 逐级回溯）、`src/model/meta.rs`（`pi_agent_dir`） | 无需适配 | 否 | 否 | Pi 自己发现并注入；客户端只在断连兜底时扫描 | — |
| 4.2 | Skills 列表与内容浏览 | `pi/docs/skills.md`（`/skill:name`；TUI 无浏览页） | `src/app/dialogs.rs:145-200`（`open_skill_dialog`）、`src/app/panes.rs`（侧栏 `skill:` 命令） | 完整支持 | 是 | 已做 | 数据来自 `get_commands` 的 `sourceInfo.path`（权威） | — |
| 4.3 | Skill 启用/禁用、作用域切换 | `pi/docs/settings.md`、CLI `-ns/--no-skills` | — | 未支持 | 是 | 否（低价值） | RPC 无开关；只能改 settings 或启动参数 | 用 1.2 的 `--pi-arg` 支持 `--no-skills` 即可 |
| 4.4 | Packages 安装 / 更新 / 删除 | `pi/docs/packages.md:7-13`、`pi/docs/cli.md:254-305` | — | 未支持 | 是 | 否 | 官方只提供 CLI（TUI 也没有管理界面）；RPC 无命令 | 保持 CLI；如需可在客户端“关于”里给出命令提示（已列出已安装包名） |
| 4.5 | Packages 列表展示 | `pi/docs/settings.md`（`packages`） | `src/app/dialogs.rs:201-370`（About 只读列表）、`src/model/runtime.rs` | 部分支持 | 是 | 否 | 只读；没有安装来源/版本/更新状态 | 解析 `pi list` 输出（`std::process`）可选 |
| 4.6 | Extension 加载与命令注册 | `pi/docs/extensions.md`、`get_commands` | `src/app/transport.rs:138-150`（`get_commands`）、`src/app/panes.rs:192-420` | 完整支持 | 否 | 已做 | Pi 负责加载；客户端负责展示与执行 | — |
| 4.7 | Extension 运行错误 | `pi/docs/json.md`（`extension_error`） | `src/app/transport.rs:150-330` → 红色 banner | 部分支持 | 是 | 否 | 只显示最近一条，无历史 | 可在 Settings 面板加“最近扩展错误”列表（内存环形缓冲） |
| 4.8 | Extension 启用/禁用、`/reload` | `pi/docs/settings.md`、`pi/docs/slash-commands.md:50` | `src/app/transport.rs:75-98`（Reconnect 整体重启） | 部分支持 | 是 | 否 | RPC 无 `reload`；重连等于全量重载但会新建会话 | 重连时带上 `--session` 即可近似 `/reload`（见 1.3） |
| 4.9 | 自定义 UI（页眉/页脚/工作指示器/自定义编辑器/主题） | `types.d.ts:101-225` | — | RPC 不提供 | 是 | 否 | 见 2.12–2.20：RPC 模式显式禁用 | 无（协议层缺失） |
| 4.10 | Prompt templates（模板命令） | `pi/docs/prompt-templates.md`、`get_commands`（`source:"prompt"`） | `src/app/transport.rs:138-150` + `src/app/panes.rs:192-420`（命令列表） | 完整支持 | 否 | 已做 | 由 Pi 发现并展开；客户端仅列出并执行 | — |

### 3.5 其他官方桌面交互

| # | 能力 | 官方位置 | 当前 GPUI 位置 | 状态 | 非 RPC 桌面能力 | 值得适配 | 缺失原因 / 官方限制 | 最小实现方案 |
|---|---|---|---|---|---|---|---|---|
| 5.1 | 会话选择（列表、切换、跨项目分组） | `pi/docs/slash-commands.md:24`、`pi/docs/sessions.md` | `src/model/session.rs:104-180`（`scan_all_sessions`）、`src/app/panes.rs:192-420`、`src/app/dialogs.rs:907-960` | 完整支持 | 是 | 已做 | RPC 无“列出会话”，客户端扫描 `~/.pi/agent/sessions` 实现 | — |
| 5.2 | 会话重命名 | `slash-commands.md:25`（`/name`） | `src/app/dialogs.rs:695-750`、`set_session_name` 分支 | 完整支持 | 是 | 已做 | — | — |
| 5.3 | 会话删除（选择器内 `ctrl+d`） | `keybindings.md:145-146` | — | RPC 不提供 | 是 | **是** | TUI 直接调 `SessionManager` 删文件；RPC 无 `delete_session` | 客户端删除 `.jsonl`（先二次确认 + 移入回收站语义：先同目录改名 `.deleted`，再提示）；需处理“当前会话”保护 |
| 5.4 | 会话树导航（切换 leaf、标签编辑、过滤） | `slash-commands.md:27`、`keybindings.md:173-183` | `src/app/panes.rs:1017-1160`（只读展示）、`src/app/transport.rs`（`get_tree`） | 部分支持 | 是 | 否 | RPC 只提供 `get_tree`/`get_entries` 读取，**没有** `set_leaf`/标签写入命令 | 只读已足够；若要跳转需 Pi 增加 RPC 命令（本阶段不做） |
| 5.5 | 文件选择（图片附件、导出路径、会话文件） | 终端 `@file` / 粘贴路径 | `src/app/dialogs.rs:640-695`（路径输入）、`src/app/dialogs.rs:750-830`（导出路径输入） | 部分支持 | 是 | **是** | 未接原生文件对话框（无 `rfd` 依赖），全部靠手输路径 | 接入 `rfd`（`AsyncFileDialog`）给“选择图片/选择导出位置/选择会话文件”三处；保持文本框作为回退 |
| 5.6 | 拖拽文件进窗口 | 终端拖拽路径 | — | 未支持 | 是 | **是** | gpui 支持 `on_drop`，但当前未注册；`ExternalPaths` 未处理 | 在根视图 `.on_drop::<ExternalPaths>` 中把图片转成 `pending_images`、其它文件填入 composer 文本路径 |
| 5.7 | 图片粘贴 | `keybindings.md:129`（`app.clipboard.pasteImage`） | `src/app/platform.rs:19-40`（PowerShell `[Windows.Forms.Clipboard]::GetImage()`）、`src/app/actions.rs`（`ctrl-shift-v`） | 部分支持 | 是 | 部分 | 仅 Windows 实现；macOS/Linux 返回 `None`（无原生剪贴板图片 API） | macOS：`pngpaste`/`osascript`；Linux：`wl-paste`/`xclip`；失败时回退到路径输入 |
| 5.8 | 导出 / 打开 / 定位文件 | `pi/dist/modes/interactive/*`（`/export`）、`pi/docs/slash-commands.md:38` | `src/app/dialogs.rs:750-830`、`src/app/platform.rs:57-107`（`open_path`/`reveal_path`） | 完整支持 | 是 | 已做 | Windows 实测；macOS/Linux 未验证 | — |
| 5.9 | 主题（pi 主题文件 `/theme`） | `pi/docs/themes.md` | `src/app/actions.rs:105-125` | 部分支持 | 是 | 否（低价值） | 语义色映射成本高 | 见 3.15 |
| 5.10 | 系统通知（任务完成、错误） | 终端 bell / OSC | banner（窗口内） | 未支持 | 是 | 否（可选） | GPUI 无系统通知 API；需 WinRT/`notify-rust` | 引入 `notify-rust`，在 `agent_settled` 且窗口非激活时提示 |
| 5.11 | 导入会话（`/import <path>`） | `slash-commands.md:31` | `src/app/dialogs.rs:907-960`（`switch_session {sessionPath}` 可打开外部 jsonl） | 部分支持 | 是 | 否 | RPC 无 `import`；`switch_session` 只是打开文件，不重写 id/cwd | 已可通过“切换会话→输入路径”覆盖大多数场景；如需严格语义用 CLI `--session` |
| 5.12 | 分享会话（`/share`） | `slash-commands.md:39` | — | RPC 不提供 | 是 | 否 | TUI 专属上传流程；RPC 无命令 | 无（需 Pi 侧提供） |
| 5.13 | Bug 报告（`/bug`） | `slash-commands.md:40`、`pi/dist/modes/interactive/bug-report.js` | — | RPC 不提供 | 是 | 否 | TUI 收集环境与日志的交互；RPC 无命令 | 低价值；可用 CLI/终端完成 |
| 5.14 | 登录 / 登出 / 凭证（`/login`、`/logout`、`pi auth`） | `slash-commands.md:15-16`、`pi/docs/cli.md:307-341` | `src/app/dialogs.rs:201-370`（只读展示 provider 与 api_key 状态） | 未支持 | 是 | 否 | OAuth 需要浏览器与终端输入；RPC 无命令 | 可启动外部终端执行 `pi auth login <provider>`；收益中等，暂不做 |
| 5.15 | MCP 管理（`/mcp`、`pi mcp *`） | `slash-commands.md:49`、`pi/docs/cli.md:343-360` | `src/model/runtime.rs`（只读列出 mcp_servers）、`get_commands` 中的 `/mcp` 扩展命令 | 部分支持 | 是 | 否 | `/mcp` 是内置扩展命令，其 UI 走 RPC 对话框（select/confirm/input），可用但受扩展实现限制 | 已有路径可用；若要完整体验需扩展自身适配 RPC |
| 5.16 | 设置编辑（`/settings`、`/scoped-models`） | `slash-commands.md:11-14`、`pi/docs/settings.md` | `src/app/dialogs.rs:201-370`（只读） | 未支持 | 是 | 部分 | RPC 无 settings/`scoped models` 命令；直接改 `settings.json` 可行但需保证原子写与热生效 | 提供“打开 settings.json”（`platform::open_path`）+ 只读摘要；保存 scoped models 需要重启/重连生效 |
| 5.17 | 快捷键说明（`/hotkeys`） | `slash-commands.md:51` | — | 未支持 | 是 | 否（低价值） | 客户端快捷键固定且数量少 | 可在 Settings 面板静态列一行键位表 |
| 5.18 | 变更日志（`/changelog`） | `slash-commands.md:52` | — | 未支持 | 是 | 否 | 纯信息展示 | 读取包内 `CHANGELOG.md` 即可（低优先级） |
| 5.19 | 上下文使用率 / 成本 / 令牌统计 | `types.d.ts:227-232`、`pi/docs/json.md` | `src/app/panes.rs:1254-1320`、`src/app/dialogs.rs:45-145`（Token usage 对话框） | 完整支持 | 是 | 已做 | — | — |
| 5.20 | 退出、窗口关闭与进程清理 | `pi/docs/cli.md:53`（`/quit`） | `src/app/mod.rs:400-410`（`Drop` → `shutdown`） | 完整支持 | 是 | 已做 | — | — |

---

## 4. 分组清单

### 4.1 已完整覆盖（GPUI 已正确覆盖）

RPC 全命令面（33 条，见 `docs/rpc-coverage-audit.md`）、扩展 UI 的 select/confirm/input/editor/notify/setStatus/setWidget(string)/setTitle/set_editor_text、超时与取消语义、会话选择/切换/重命名/分叉/克隆/新建、模型与思考等级、手动与自动压缩展示、导出 HTML + 打开/定位、消息复制、Token/成本统计、Skill 列表与内容浏览、扩展命令执行、bash 执行与中止、断线检测与重连、窗口关闭清理。

### 4.2 部分覆盖（已有实现，交互或行为不完整）

1. 启动参数（`extra_args` 未接线）与环境变量（无 UI 注入）— #1.2/#1.8
2. 项目信任（只有 `--approve`，无 `--no-approve`、无 trust.json 写入）— #1.6
3. 快捷键（写死、缺 `ctrl-l/ctrl-o/ctrl-x`）— #3.1
4. 命令输入（无行内补全，只有侧栏列表）— #3.4
5. 工具/思考折叠（只有逐条，无全局开关）— #3.8/#3.9
6. 状态栏（缺 git 分支、成本、上下文百分比）— #3.12
7. 主题（只有明暗两档）— #3.15/#5.9
8. Packages（只读列表）— #4.5
9. 扩展错误（只显示最近一条）— #4.7
10. `/reload`（用整进程重连近似，且新会话）— #4.8
11. 文件选择（纯手输路径）— #5.5
12. 图片粘贴（仅 Windows）— #5.7
13. 会话树（只读，无法切 leaf / 改标签 / 过滤）— #5.4
14. 导入会话（`switch_session` 近似）— #5.11
15. MCP（依赖 `/mcp` 扩展在 RPC 下的 UI 能力）— #5.15
16. 设置编辑（只读展示）— #5.16

### 4.3 尚未实现（官方有、GPUI 未覆盖、且 RPC 之外可做）

1. 输入历史回溯（`up/down` 历史）— #3.3
2. 转录搜索（`ctrl+shift+f`）— #3.6
3. 历史消息跳转 — #3.7
4. 外部编辑器 — #3.11
5. 拖拽文件 — #5.6
6. 会话删除 — #5.3（RPC 无命令，但可做文件级安全删除）
7. 系统通知 — #5.10
8. `!!command`（把结果排除出上下文）— #3.16

### 4.4 RPC 无法提供（受协议限制，当前不可实现）

1. `custom()` 自定义组件/覆盖层 — #2.12
2. `setFooter` / `setHeader` — #2.13
3. `getEditorText` — #2.11
4. `onTerminalInput` — #2.17
5. `setEditorComponent` / `addAutocompleteProvider` — #2.18/#2.19
6. 扩展主题控制（`setTheme` 等）— #2.20
7. 组件工厂形式的 `setWidget` — #2.8
8. 会话树 leaf 跳转 / 标签写入 — #5.4
9. `/share`、`/bug` — #5.12/#5.13

### 4.5 TUI 专属但值得 GPUI 适配

1. 输入历史回溯（#3.3）— 桌面输入框同样需要
2. 转录搜索与跳转（#3.6/#3.7）— 长会话刚需
3. 命令/文件行内补全（#3.4）— 降低输入成本
4. 原生文件选择（#5.5）— 桌面惯例
5. 拖拽图片/文件（#5.6）— 桌面惯例
6. 会话删除（#5.3）— 选择器已有列表，缺删除入口

### 4.6 明确不需要实现（Pi 自动处理，或属终端专属）

1. Skills 发现/加载（Pi 负责，客户端只展示）— #4.1
2. Packages 安装/更新/删除（官方只给 CLI，TUI 同）— #4.4
3. 工作指示器 / 隐藏思考标签 / 工具展开状态（RPC 明确禁用，宿主自决）— #2.14–#2.16
4. 打印 / JSON 模式 — #1.5
5. alt-screen、鼠标选择、copy mode、OSC 状态 — #3.13/#3.14
6. `/changelog`、`/hotkeys`、`/bug`、`/share`（信息性或 TUI 专属）— #5.12/#5.13/#5.17/#5.18
7. `pi --export` 任意文件导出（当前会话已覆盖）— #1.7

---

## 5. 结论

1. **是否已覆盖官方桌面交互能力**：核心工作流（会话、对话、工具、扩展对话框、状态与统计、导出/打开、断线与重连）已覆盖；桌面惯例类交互（原生文件选择、拖拽、搜索、历史、删除）仍有缺口。
2. **是否存在遗漏的非 RPC 交互**：存在，且已逐项列出（§4.2/§4.3），没有发现未审计的官方交互面：CLI 参数表、TUI 斜杠命令表、Keybindings 动作表、`ExtensionUIContext` 全部方法、Packages/MCP/凭证命令均已逐条对照。
3. **值得进入下一阶段的能力（建议顺序）**：
   - P1：启动参数透传（#1.2）、转录搜索（#3.6）、原生文件选择（#5.5）、拖拽（#5.6）；
   - P2：会话删除（#5.3）、命令补全（#3.4）、输入历史（#3.3）、图片粘贴跨平台（#5.7）；
   - P3：状态栏补齐（#3.12）、信任写入（#1.6）、设置编辑入口（#5.16）。
4. **受 RPC 限制、当前无法完整实现**：扩展自定义 UI（`custom`/footer/header/editor 组件/主题/自动补全）、会话树跳转与标签、`/share`、`/bug`、`getEditorText`、终端原始输入。这些需要 Pi 侧新增 RPC 命令或事件，客户端单方面无法补齐。

---

## 6. 附：审计边界与证据

- **仅审计用户可见的桌面交互**，不审计 agent 内部实现（模型调用、工具执行、压缩算法、会话存储格式）。
- 所有“RPC 不提供”结论均以 `pi/dist/modes/rpc/rpc-mode.js` 的实际实现为依据，而非文档推测；所有“未支持”结论均以本仓库源码 `grep` 为空或有明确注释为依据。
- 未在 macOS/Linux 实机运行，相关平台代码路径（`platform.rs` 的 `open_path`/`reveal_path`、`rpc.rs` 的 Unix 分支、`#[cfg(not(windows))]` 测试）仅经过编译期检查，标记为“未验证”。
- 本阶段未修改任何代码；发现的小缺陷（如工具结果卡片与 Tool result 卡片重复展示同一段文本、`LoadEntries` 全量刷新语义）仅记录于此，未扩大范围处理。
