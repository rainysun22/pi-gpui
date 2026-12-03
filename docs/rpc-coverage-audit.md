# Pi Agent RPC 功能覆盖率审计报告

- 审计对象：`pi-gpui`（GPUI Kit 0.12 桌面客户端）
- 审计基准：Pi Agent **1.7.0**（本机安装版 = 官方最新版）
- 审计日期：2026-12-03
- 审计性质：**只读审计**。未修改 pi-gpui 源码、未修改 Pi Agent、未改动任何会话数据
- 结论摘要：**官方 RPC 核心能力已覆盖**；无整块缺失；主要风险集中在 `prompt.disposition`、Extension UI `timeout`、响应 `id` 关联等协议语义细节

---

## 1. 审计基准（已核实，非旧文档推断）

| 项 | 结论 | 证据 |
|---|---|---|
| 实际安装版本 | **1.7.0** | `C:\Users\Liuzifeng\.pi\agent\install\releases\1.7.0\node_modules\@earendil-works\pi-coding-agent\package.json` |
| 官方最新版 | **1.7.0**（无更新） | `npm view @earendil-works/pi-coding-agent version` → `1.7.0`；dist-tags `latest=1.7.0` |
| 命令清单来源 | `docs/rpc-commands.md`（33 条）与 `dist/modes/rpc/rpc-mode.js` 的 33 个 `case` **完全一致** | 脚本比对结果：`docs-not-dispatch=[]`、`dispatch-not-docs=[]` |
| 事件清单来源 | `docs/json.md` + `dist/core/agent-session.js` 实际 `_emit` | 23 个 session 事件 + `extension_error` / `extension_ui_request` / `response` |
| Extension UI 来源 | `docs/rpc-extension-ui.md` | 4 个阻塞式对话框 + 5 个单向方法 |
| 互操作模型 | 传输层为 `pi --mode rpc` 子进程 + JSONL | 与 `docs/rpc.md` 一致 |

规模：**33 个 RPC 命令、25 个下行事件、9 个 Extension UI 方法、1 个上行 `extension_ui_response`**。

---

## 2. 覆盖率总览

| 类别 | 完整支持 | 部分支持 | 未支持 | 不适用 | 协议兼容风险 |
|---|---|---|---|---|---|
| RPC 命令（33） | 30 | 2（`export_html`、`clear_queue`） | 0 | 0 | 1（`prompt` disposition；`steer`/`follow_up` 走等价路径） |
| 下行事件（25） | 22 | 2（`entry_appended`、`summarization_retry_attempt_start`） | 0 | 1（`turn_start`/`turn_end` 仅透传，无需 UI 处理） | 1（`extension_ui_request.timeout`） |
| Extension UI（9） | 9 | 0 | 0 | 0 | 1（超时未跟踪） |
| 会话管理 | 创建 / 切换 / 加载 / 重命名 / fork / clone | 恢复（无启动期 `--continue`） | 删除（RPC 无此命令） | 删除 | — |
| Packages / Skills | 斜杠命令、技能浏览 | 包管理只读展示 | 包安装 / 删除（仅 CLI） | 包管理（RPC 不提供） | — |
| 权限审批 | 项目信任显式开关 `--approve-project` | — | 逐工具审批 | 逐工具审批（Pi 本身不提供） | — |

---

## 3. RPC 命令逐项

| 命令 | 状态 | 源码位置 |
|---|---|---|
| `prompt` | 协议兼容问题（未读 `disposition`） | `src/app/actions.rs:118` 构造并发送；`src/app/transport.rs:299` 仅按 `success` 处理 |
| `steer` / `follow_up` | 已支持（等价路径） | 不发该命令，改用 `prompt` + `streamingBehavior:"steer"/"followUp"`：`src/app/actions.rs:139-143` |
| `abort` | 完整 | `src/app/actions.rs:36`（Stop）、`src/app/transport.rs:49`（Esc） |
| `clear_queue` | **部分**：仅清空本地队列显示，不回填编辑器、排队文本丢失 | `src/app/actions.rs:43`、`src/app/transport.rs:376` |
| `new_session` | 完整（未暴露可选 `parentSession`） | `src/app/actions.rs:33`；响应 `src/app/transport.rs:399` |
| `get_state` | 完整（含 `sessionName` 缺省保留） | `src/app/transport.rs:79`；`src/model/meta.rs` `Status::apply` |
| `get_messages` | 完整 | `src/app/transport.rs:80`；`src/model/conversation.rs` |
| `set_model` / `get_available_models` | 完整 | `src/app/dialogs.rs:446/371`、`src/app/transport.rs:353/335` |
| `cycle_model` | 完整（含快捷键 Ctrl+Shift+M） | `src/app/actions.rs:53`；`src/app/mod.rs:187-196` |
| `set_thinking_level` / `get_available_thinking_levels` | 完整 | `src/app/dialogs.rs:518/473`、`src/app/transport.rs:371/323` |
| `cycle_thinking_level` | 完整 | `src/app/actions.rs:57` |
| `set_steering_mode` / `set_follow_up_mode` | 完整 | `src/app/panes.rs:956/974` |
| `compact` | 完整（支持 `customInstructions`） | `src/app/dialogs.rs:531/568` |
| `set_auto_compaction` / `set_auto_retry` | 完整 | `src/app/panes.rs:917/925` |
| `abort_retry` | 完整 | `src/app/actions.rs:46` |
| `bash` / `abort_bash` | 完整（含 `excludeFromContext`、逐条取消） | `src/app/dialogs.rs:576/611`、`src/app/actions.rs:49/165`、`src/app/panes.rs:1125` |
| `get_session_stats` | 完整 | `src/app/transport.rs:334`、`src/app/dialogs.rs:39` |
| `export_html` | **部分**：不传 `outputPath`，只显示返回路径，不打开文件 | `src/app/actions.rs:85`、`src/app/transport.rs:427` |
| `switch_session` | 完整（路径对话框 + 会话列表点击） | `src/app/dialogs.rs:744/782`、`src/app/actions.rs:219` |
| `fork` / `get_fork_messages` / `clone` | 完整 | `src/app/dialogs.rs:796/816`、`src/app/transport.rs:388`、`src/app/actions.rs:78/82` |
| `get_entries` / `get_tree` | 完整（`since` 增量未用，全量拉取） | `src/app/actions.rs:63`、`src/app/transport.rs:381/440`、`src/app/panes.rs:982` |
| `get_last_assistant_text` | 完整（复制到剪贴板） | `src/app/actions.rs:60`、`src/app/transport.rs:431` |
| `set_session_name` | 完整（已修：响应无 data，不再回读 `data.name`） | `src/app/dialogs.rs:689`、`src/app/transport.rs:411` |
| `get_commands` | 完整（按 source 展示，skill 可点开） | `src/app/transport.rs:340`、`src/app/panes.rs:192` |

---

## 4. 事件处理逐项

| 事件 | 状态 | 位置 |
|---|---|---|
| `agent_start` / `agent_settled` | 完整 | `src/app/transport.rs:107/109` |
| `queue_update`（steering + followUp） | 完整 | `src/app/transport.rs:114` |
| `session_info_changed` / `thinking_level_changed` | 完整 | `src/app/transport.rs:119/122` |
| `compaction_start` / `compaction_end`（兼容 `auto_compaction_*`） | 完整 | `src/app/transport.rs:128`、`src/app/transport.rs:238`、`src/model/compaction.rs:53` |
| `auto_retry_start` / `auto_retry_end` | 完整 | `src/app/transport.rs:132/140` |
| `summarization_retry_scheduled` / `summarization_retry_finished` | 完整 | `src/app/transport.rs:147/154` |
| `summarization_retry_attempt_start` | **未处理**（仅活动文案缺失） | 落入 `src/app/transport.rs` 默认分支 |
| `bash_execution_update` | 完整 | `src/app/transport.rs:163` |
| `extension_error` | 完整 | `src/app/transport.rs:155` |
| `extension_ui_request` | 完整 | `src/app/transport.rs:454` |
| `message_start` / `message_update` / `message_end`、`tool_execution_*`、`agent_end`、`turn_*` | 完整 | `src/app/transport.rs:170-178` → `src/model/conversation.rs:136-146`、`src/model/conversation.rs:311` |
| `entry_appended` | **部分**：仅透传，不据此刷新 Session Tree / Entries | `src/app/transport.rs` 分组分支 |

---

## 5. Extension UI 与相关能力

| 能力 | 状态 | 位置 |
|---|---|---|
| `select` / `confirm` / `input` / `editor` 对话框 | 完整（含 `.on_cancel` → `cancelled:true`） | `src/app/transport.rs:454`、`src/model/meta.rs:193` |
| 对话框首帧自动聚焦 | 完整 | `src/app/transport.rs:454` 内 `Cell<bool>` 首帧 focus |
| `notify` / `setStatus` / `setWidget` / `setTitle` / `set_editor_text` | 完整 | `src/app/transport.rs:463-520`；状态栏 `src/app/panes.rs:1260`；组件区域 `src/app/panes.rs:610-612/634` |
| 取消回执协议（`extension_ui_response` + `cancelled`） | 完整（X / Esc / 背景 / Cancel 四条路径均回执） | `src/app/dialogs.rs`、`src/model/meta.rs:193` |
| `timeout` 到期处理 | **未跟踪**（对话框会残留） | `src/app/transport.rs:454` |
| Skills 浏览（`get_commands` → `source:"skill"`） | 完整 | `src/app/dialogs.rs:139/173`、`src/model/runtime.rs:44/250` |
| Packages | 只读展示（安装/删除属 CLI） | `src/app/dialogs.rs:195` |

---

## 6. 缺失与不兼容问题（含影响）

### P0 —— 影响正确性或会造成“假死”

1. **`prompt` 的 `disposition` 未处理**（`src/app/transport.rs:299`）
   当前无论 `started` / `queued` / `handled` 都乐观置 `streaming = true, activity = "Thinking"`。扩展命令（`get_commands` 中 `source:"extension"`，例如 `/ui-probe`）返回 `handled` 且未启动 turn 时，界面可能一直停留在“Thinking”，直到下一次 `refresh`。
   建议：读取 `data.disposition`，在 `handled` / `queued` 时回滚乐观状态。准确行为**需实测**。

2. **Extension UI 的 `timeout` 未跟踪**（`src/app/transport.rs:454`）
   Pi 超时后自行 resolve，但对话框仍留在屏幕上；用户再点 Submit 会发出对已结束请求的 `extension_ui_response`（Pi 忽略，但 UI 状态与协议状态不一致）。
   建议：记录 `timeout`，到点自动关闭并抑制迟发响应。

### P1 —— 交互与状态同步缺口

3. `clear_queue` 丢弃排队文本（`src/app/transport.rs:376`）。官方 TUI 会把队列内容回填编辑器；当前用户排队消息不可恢复。建议用 `queue_update` 已缓存的 `steering` / `follow_up` 回填 composer。
4. `entry_appended` 不触发树 / entries 刷新（`src/app/transport.rs` 分组分支），重建会话后需手动点 `entries` / `tree` 刷新。
5. **响应未按 `id` 关联**（`handle_response` 只用 `command` 字段，`src/app/transport.rs:299`）。并发同名请求（连续两次 `prompt`、`compact`）理论上可错序；`request()` 已生成 `rpc-N` 但未使用。

### P2 —— 能力细节

6. `export_html` 不支持自定义输出路径；成功后不打开 / 不定位文件。
7. `new_session.parentSession`、`get_entries.since` 未使用（功能不缺失，但少了增量 / 分支能力）。
8. `summarization_retry_attempt_start` 未处理；`agent_end.willRetry` 未使用（已由 `auto_retry_*` 覆盖主要显示）。
9. 启动期 `--continue` / `--resume` / `--session` 未暴露（可在 UI 内切换会话，故非阻塞）。

### 确认不属于缺陷（不要误判为缺失）

- **会话“删除”**：RPC 无该命令（仅 TUI 会话选择器支持），pi-gpui 也不删除任何文件 → 不适用，且符合“不删除用户数据”。
- **逐工具权限审批**：Pi 明确不逐次询问（`docs/security.md:3-5`），`--approve` 仅控制项目信任（`docs/security.md:59-63`）。pi-gpui 默认不传 `--approve`，仅 `--approve-project` 显式开启（`src/rpc.rs:389-437`）。
- **包安装 / 删除**：`pi install/list/remove/update` 属 CLI（`docs/packages.md:7-13`），RPC 无对应命令；UI 只读展示已配置包（`src/app/dialogs.rs:195`）+ 扩展斜杠命令可执行，属正确分工。
- **Skills 发现与注入**：由 Pi 完成；UI 通过 `get_commands`（`source:"skill"`、`sourceInfo.path`）+ `SKILL.md` 阅读（`src/app/dialogs.rs:139`、`src/model/runtime.rs:44/250`）适配即可。

---

## 7. 需要实测的项目（静态不可判定）

1. `/ui-probe` 这类扩展命令触发 `prompt` 的 `disposition=handled` 时，Pi 是否仍发 `agent_settled`（决定问题 1 的严重度）。
2. Extension UI `timeout` 到期后，Pi 是否发送任何收尾事件。
3. 并发同名命令的响应顺序（问题 5 是否可复现）。
4. 大体量 `bash` / 工具输出下的截断与滚动性能。
5. macOS / Linux 启动分支：已确认无法在本机交叉验证（`cargo check --target x86_64-unknown-linux-gnu` 因缺 `x86_64-linux-gnu-gcc` 失败），仅 Windows 实测通过。

---

## 8. 下一阶段优先级建议

- **P0**：`prompt` 响应语义（`disposition` + 失败时回滚乐观状态）；Extension UI 超时自动收尾。
- **P1**：`clear_queue` 文本回填；`entry_appended` 驱动树 / entries 刷新；响应按 `id` 关联。
- **P2**：`export_html` 路径与打开动作；`since` / `parentSession`；`summarization_retry_attempt_start`；非 Windows 平台验证。

---

## 9. 结论

- **pi-gpui 已覆盖 Pi Agent 官方 RPC 的核心能力**：33/33 命令均有实现路径（其中 `steer` / `follow_up` 采用官方等价的 `prompt + streamingBehavior`）；25 个下行事件中 22 个完整处理、2 个部分（`entry_appended`、`summarization_retry_attempt_start`）、1 个无需 UI 处理；9/9 Extension UI 方法全部实现（含取消回执）；会话创建 / 切换 / 加载 / 重命名 / fork / clone、模型与 Thinking、压缩、重试、Bash、错误与断线重连均已落地。
- **没有整块缺失的 RPC 功能**；真正的风险集中在“协议语义细节”，而非覆盖面：`prompt.disposition`、Extension UI `timeout`、响应 `id` 关联，以及 `clear_queue` 回填与 `entry_appended` 刷新。
- **最值得下一阶段实现的具体功能（按顺序）**：
  1. `prompt` 响应语义处理（`disposition` + 失败回滚）；
  2. 扩展 UI 超时的自动关闭与迟发响应抑制；
  3. 队列文本回填；
  4. 事件驱动的树 / entries 增量刷新；
  5. 响应 `id` 关联与请求超时。
