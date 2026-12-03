# pi-gpui 端到端验收报告（Windows / Pi Agent 1.7.0）

- 验收对象：`pi-gpui`（GPUI Kit 桌面客户端），工作区 `E:/dsh_workspace/pi-gpui`
- 基线提交：`2f3a8ab`（本轮修复未提交时就地验证，修复后重新编译运行复核）
- 验收日期：2026-12-04
- 验收方式：**只在应用 UI 内操作**（截图 + 模拟点击/键盘），不使用 Pi TUI/CLI，不对 Pi Agent 做任何修改
- 结论：**PASS（Windows）**；macOS / Linux 未验证（见第 7 节）

## 1. 环境与版本

| 项 | 值 |
| --- | --- |
| Pi Agent | 1.7.0（`C:\Users\Liuzifeng\.pi\agent\install\releases\1.7.0`，与 npm `latest` 一致） |
| 模型 | `deepseek-v4.1-flash`（provider `opencode-go`，1,000,000 ctx） |
| pi-gpui | `target/debug/pi-gpui.exe`，本轮修复后重新构建 |
| 操作系统 | Windows 10/11 x64，DPI 96，窗口区 `112,61 – 1448,960` |
| 探针工程 | `C:\tmp\probe-proj`，扩展 `ui-probe.ts`（`/ui-probe` `/ui-select` `/ui-input` `/ui-editor` `/noop` `/ui-timeout` `/ui-slow` `/append-entry`） |
| Agent 目录 | `C:\tmp\pi-agent-clean`（最小 settings，避免 `billion-context` 抢占 compaction，仅保留探针扩展） |
| 追踪 | `PI_GPUI_LOG` 记录双向 JSONL，用于核对 UI 状态与协议记录一致 |

## 2. 场景矩阵

### 2.1 启动 / 连接

| # | 步骤 | 预期 | 实际 | 结论 |
| --- | --- | --- | --- | --- |
| 1 | `pi-gpui.exe --approve-project` | 连接成功，模型/命令/会话统计出现 | 8 个初始请求（`get_state`/`get_messages`/`get_session_stats`/`get_available_models`/`get_commands`/`get_available_thinking_levels`/`get_tree` + 会话扫描）；模型 chip、11 条命令、统计正常；连接耗时约 10–12 s | PASS |
| 2 | 不带 `--approve-project` | 项目扩展命令不加载（信任边界） | 仅 3 条全局命令（`/llama` `/mcp` `/skill:gpui-kit`） | PASS |
| 3 | 未知参数 `--new-session` | 明确报错 | 进程退出码 2 + usage 文本 | PASS |
| 4 | `--session deadbeef` | 错误可见、不崩溃 | pi 退出 1，横幅 `pi exited with code 1 …` 并列出实际参数 | PASS |
| 5 | `--resume` | 明确拒绝 | 退出码 2：`pi --resume opens the interactive session picker, which RPC mode cannot drive` | PASS |
| 6 | `--continue --session x` | 互斥报错 | 退出码 2：`pass only one of --continue and --session` | PASS |
| 7 | `--continue` / `--session <path>` | 打开目标会话 | 均恢复正确会话（Id、5 条消息、25.1k tokens） | PASS |

### 2.2 会话

| # | 步骤 | 预期 | 实际 | 结论 |
| --- | --- | --- | --- | --- |
| 8 | 侧栏会话行切换 | 对话/Entries/Tree 全部替换 | `switch_session`；条目 9 → 34 条，无旧会话残留 | PASS |
| 9 | 铅笔重命名 | 名称即时更新并持久 | `set_session_name` 成功；本轮修复后侧栏同步刷新 | PASS |
| 10 | 头部 `fork` → 选消息 | 列出用户消息，可从该点分叉 | 修复后列出 4 条；新会话 `01a23ce4…`，header 带 `parentSession` | PASS |
| 11 | `Clone session` | 复制为新会话 | 新 Id `01a23ce7…`，历史复制 | PASS |
| 12 | `+`（从历史新建） | 可选“空白”或历史会话作父 | 弹窗列出空白 + 各工程会话，选择后 `new_session {parentSession}`，新文件 header 含父会话 | PASS |
| 13 | 删除会话 | Pi 1.7.0 无对应 RPC 命令 | 未实现（N/A，审计已记录） | N/A |
| 14 | 重连后会话 | 不串会话 | 重连产生新会话 Id，Entries 清空 | PASS |

### 2.3 对话

| # | 步骤 | 预期 | 实际 | 结论 |
| --- | --- | --- | --- | --- |
| 15 | 发送 prompt 并流式输出 | 增量渲染，状态为 Streaming | `message_update` 增量渲染，footer `Streaming · Thinking`，Stop/Queue 替换 Send | PASS |
| 16 | Stop（流式） | 立即中止，UI 回到空闲 | `{"type":"abort"}`；消息行红色 `Request was aborted`，footer `Ready` | PASS |
| 17 | Queue（流式） | 排队并在本轮后执行 | `"streamingBehavior":"followUp"`，状态栏 `1 queued`，琥珀色排队条，按序执行 | PASS |
| 18 | 空闲时点击 Send | 提交 | `disposition:"started"`，正常开始 | PASS |
| 19 | 扩展命令 `/noop`（消费 prompt） | 不进入 turn，不假装在跑 | `disposition:"handled"`，扩展写入结果，footer `Ready`，横幅 `noop handled` | PASS |
| 20 | `Esc`（流式） | 中止 | 发送 `clear_queue` + `abort`，运行停止 | PASS（见 5.2 的注入方式说明） |
| 21 | `Esc`（空闲） | 清横幅/不误伤 | 仅清除提示，不发送请求 | PASS |
| 22 | prompt 被拒（compaction 中） | 失败可见、文本回填 | `success:false` + 红色横幅 `Cannot submit a prompt while compaction is in progress…`，输入内容回到编辑器 | PASS |
| 23 | 自动压缩（threshold） | 事件驱动、状态可见、结束刷新 | `compaction_start/end`（`aborted:false`，`tokensBefore 6600 → estimatedTokensAfter 2194`）；footer `Auto-compacting (threshold)…`，检查器 `Compacting automatic`，结束后 `Last compaction Auto-compaction · 7.0k → 2.5k`，transcript 出现可展开摘要卡 | PASS |
| 24 | 会话条目逐条追加 | Entries 增量、不整表刷新 | `/append-entry` → 单条 upsert + 仅结构变化时 `get_tree`（0 次 `get_entries`） | PASS |
| 25 | 系统提示不入 transcript | 与重载视图一致 | 修复后实时视图不再出现随后消失的 System 卡 | PASS |

### 2.4 工具

| # | 步骤 | 预期 | 实际 | 结论 |
| --- | --- | --- | --- | --- |
| 26 | bash 成功 | 参数/输出/耗时 | 卡片 `bash done 233ms`，输出完整 | PASS |
| 27 | bash 失败（exit 3） | 错误可见 | 卡片 `bash error`、`(no output)`、`Command exited with code 3` | PASS |
| 28 | 长命令 + 中断 | 运行中状态、可中断 | 卡片显示琥珀 `running`；Stop 后 `Command aborted`，结果 `This operation was aborted` | PASS |
| 29 | 工具结果文本 | 显示正文而非 JSON | 修复后字符串化 JSON / `content[]` / 图片占位均正确渲染 | PASS |

### 2.5 扩展 UI（Extension UI 协议）

| # | 步骤 | 预期 | 实际（扩展侧观察） | 结论 |
| --- | --- | --- | --- | --- |
| 30 | `/ui-probe` → Confirm | 回传 `confirmed:true` | `{"answer": true}` | PASS |
| 31 | `/ui-probe` → Esc / Cancel / X | 回传 `cancelled:true`，扩展不挂起 | `{"answer": false}`，协议记录 `cancelled:true` | PASS |
| 32 | `/ui-select` → 点 beta | 回传选择值 | `{"choice": "beta"}` | PASS |
| 33 | `/ui-select` → Esc | 取消 | `undefined` + `cancelled:true` | PASS |
| 34 | `/ui-input` → 粘贴 + Submit | 回传文本（含空格） | `{"text": "hello from e2e"}` | PASS |
| 35 | `/ui-input` → Cancel | 取消 | `undefined` + `cancelled:true` | PASS |
| 36 | `/ui-editor` → 多行编辑 + Submit | 保留换行 | `{"text": "rewritten by e2e\nsecond line"}` | PASS |
| 37 | `/ui-editor` → Esc | 取消 | `undefined` + `cancelled:true` | PASS |
| 38 | `/ui-timeout`（`timeout:1500`） | 超时自动关闭、不发送迟到响应 | 对话框约 1.5 s 自动关闭 + 琥珀横幅；扩展得到 `false`，之后无迟到响应 | PASS |
| 39 | `notify` / `setStatus` / `setWidget` / `setTitle` / `set_editor_text` | 均有 UI 呈现 | 横幅、状态栏、编辑器上下方 widget、标题、编辑器回填均已接通（本轮以横幅/标题为主观验证） | PASS |

### 2.6 恢复

| # | 步骤 | 预期 | 实际 | 结论 |
| --- | --- | --- | --- | --- |
| 40 | 杀掉 pi 子进程 | 明确错误 + 可重连 | 红色横幅 `pi exited with code -1 — press Reconnect to restart it`，检查器出现红色 `Reconnect to pi`，streaming 复位 | PASS |
| 41 | 点击 Reconnect | 重新握手、可继续工作 | 新会话 `01a23d11…`，模型/命令恢复；发送 `reply with the single word pong` 得到回答 | PASS |
| 42 | 迟到响应 | 不影响后续状态 | 单元测试覆盖（`take_issued` 只认领一次、迟到计数提示）；Pi 1.7.0 实际每个 id 只回一次，无法在真实链路构造 | N/A（单测覆盖） |

## 3. 本轮发现并修复的缺陷

1. **实时视图与重载视图不一致**（`src/model/conversation.rs`）
   `message_end` 对 `role == "system"` 也会生成卡片，但 `Conversation::load`（`get_messages` 后）会丢弃系统消息，
   导致卡片出现后随即消失。修复为实时路径同样跳过系统消息；新增测试
   `the_live_view_skips_the_system_prompt_like_a_reload_does`。
2. **Fork 对话框永远为空**（`src/app/dialogs.rs` `open_fork_dialog`）
   打开对话框时拷贝了 `fork_points`，而 `get_fork_messages` 的响应在对话框打开之后才到。改为每帧从实体读取。
3. **Fork 头部按钮不可见**（`src/app/panes.rs`）
   内置图标字体没有 `IconName::GitFork` / `GitBranch` 字形，按钮渲染为透明热区。改为带文字 `fork` 的按钮。
4. **重命名后侧栏不刷新**（`src/app/transport.rs`）
   侧栏标题来自会话文件扫描，`set_session_name` 成功后没有重新扫描。现在成功后调用 `refresh_sessions`。
5. **Escape 在对话框打开时的语义**（`src/app/transport.rs` `interrupt`）
   Escape 绑定在应用上下文，对话框焦点下不会收到按键；原实现会在有模态框时直接中止运行。现在先关闭最上层弹层
   （扩展对话框同时回传 `cancelled:true`），再考虑中止/清横幅。

> 说明：本轮曾观察到 “Escape 完全无响应”，最终定位为**测试注入方式问题**（SendKeys 的 `{ESC}` 在中文输入法激活时被吞掉）。
> 改为向窗口投递 `WM_KEYDOWN/WM_KEYUP (VK_ESCAPE)` 后，中止与对话框取消均正常，应用代码无缺陷（已回退为此前的按键绑定配置）。

## 4. 测试与静态检查

```
cargo fmt                              # 已格式化
cargo clippy --all-targets             # 无 warning / error
cargo test                             # 56 passed; 0 failed
cargo check --all-targets              # 通过
```

新增/更新的测试：

- `src/model/tests.rs`：`the_live_view_skips_the_system_prompt_like_a_reload_does`（系统提示丢弃一致性）
- 既有的 P0/P1/P2 测试全量回归（disposition、超时竞态、队列回填、entries 合并、导出路径、会话参数等）保持通过

## 5. 验证边界与说明

1. **验证方式**：所有 UI 操作通过窗口级自动化完成（点击、剪贴板粘贴、窗口消息投递按键），未使用 Pi 的 TUI/CLI 作为验证手段；
   Pi 侧行为仅通过其 RPC 记录（`PI_GPUI_LOG`）与扩展写出的结果文件确认。
2. **按键注入**：`SendKeys` 的空格/`{ESC}` 在中文输入法下不可靠（会丢空格或被组合态吞掉），因此按键类场景改用窗口消息注入；
   真实键盘行为一致。
3. **未经 UI 覆盖、仅有单测或无法构造的行为**（如实记录，未用单测冒充实测）：
   - 迟到/重复 `response`（Pi 每个 id 只回一次）
   - `prompt` 缺少 `disposition`（Pi 1.7.0 总会携带）
   - 摘要重试事件（`summarization_retry_*`，需要真实失败才能触发）
   - 扩展 UI 的 `timeout` 与用户回答“同时发生”的竞态（真实链路毫秒级不可控）
4. **未在 UI 中重复验证**：`export_html` 的成功/失败/自定义路径与 `--continue`/`--session` 行为已在上一轮实测，
   本轮只做回归抽查。
5. **会话删除、包管理**：Pi 1.7.0 无对应 RPC（删除仅在 TUI 会话选择器内），按审计结论记为 N/A。

## 6. 平台覆盖

| 平台 | 状态 | 说明 |
| --- | --- | --- |
| Windows x64 | **已实测** | 本报告全部场景 |
| macOS | 未验证 | 无可用宿主；启动分支（直接 spawn、`open`/`open -R`）仅编译期覆盖 |
| Linux | 未验证 | 无可用宿主；交叉编译因缺少 `x86_64-linux-gnu-gcc` 无法完成类型检查 |

## 7. 遗留问题

1. `panes.rs` 仍是最大的 UI 文件（检查器单函数较长），本轮按约束未拆分。
2. 工具输出在“工具卡片”和“Tool result”卡片中各出现一次（信息重复，属既有权衡）。
3. 扩展对话框打开期间 footer 仍显示 `Thinking`（prompt 响应被扩展处理阻塞），未在本次范围内调整。
4. macOS/Linux 的启动与文件打开/定位需要真实宿主验证。
5. 摘要重试、迟到响应等边界行为当前只有单元测试覆盖，无法在真实链路稳定复现。

## 8. 结论

- Windows 真实环境下，pi-gpui 对 Pi Agent 1.7.0 的 RPC 功能覆盖与 UI 状态一致性达到验收要求，核心链路全部 PASS；
  能力缺口（会话删除、包管理）均为 Pi 1.7.0 无 RPC 支持，记录为 N/A。
- 本轮修复 5 个确认缺陷（实时/重载不一致、fork 对话框、不可见图标按钮、重命名后侧栏不刷新、模态框下的 Escape 语义），
  其余观察项经排查为测试注入或既有设计权衡，未做无依据改动。
- macOS / Linux 明确标记为未验证，不作为本次验收通过范围。
