# pi-gpui 界面重设计：Zed × DeepSeek Harness

> 版本：v1 草案（2026-12-05）
> 对象：`E:/dsh_workspace/pi-gpui`（Rust + GPUI，`gpui-kit 0.12`；`gpui_kit::component` 即 `gpui-component 0.12`）
> 参照物：Zed 编辑器（主基调，约 80%）＋ DeepSeek Harness（仅遥测层，约 20%）
> 配图：`docs/ui-redesign-mockup-dark.svg`（1240×940，深色主窗口 + 色板）
> 约束：**功能完整性优先**——现有 35 个 `UiAction`、12 个对话框、3 个检查器 Tab、桥扩展、压缩暂存、扩展 UI 子协议，全部保留并在新布局中有明确落点（见 §7）。

---

## 1. 设计基调

### 1.1 为什么是「Zed 为主」

Zed 的界面语言可以拆成 8 条可执行规则，这套客户端几乎全部适用（它是一个「读大量的文字、偶尔点一下按钮」的窗口）：

| # | Zed 规则 | 在本项目中的含义 |
|---|---|---|
| 1 | **文字优先**：界面由排版而不是装饰承载层级 | 消息不用气泡、不描边、不加阴影；用字号、字重、灰度、留白区分角色 |
| 2 | **1px 发丝线**：分割靠 hairline，不靠大色块 | 标题栏、侧栏、检查器、状态栏全部单线分割；面板同色（`panel`），仅靠线区分 |
| 3 | **克制的强调色**：一屏最多一处蓝 | accent 只给：当前会话行左轨、焦点环、流式光标、分段标签下划线 |
| 4 | **小号大写标签**：`10px / letter-spacing 1.2 / muted` 做分区标题 | `SESSIONS`、`COMMANDS`、`CONTEXT`、`TOKENS`、`QUEUE` |
| 5 | **等宽即元数据**：一切数字、ID、路径、时间戳用 mono | 会话时间、消息数、cwd、token、cost、耗时、退出码 |
| 6 | **键盘优先**：每个鼠标动作都有快捷键，界面上标注键位 | `⌘K` 命令面板、`⌘⇧P` 等；快捷键在 tooltip 与 footer 提示里出现 |
| 7 | **无模态打断**：能内联就不弹窗 | 重命名 → 检查器内联输入；模型/思考级别 → 命令面板；只有破坏性/长表单才用对话框 |
| 8 | **密度可读**：行高让位于信息密度，但正文行宽 ≤ 76ch | 13px/20px 正文，对话列最大宽度 720px |

### 1.2 DeepSeek Harness 的贡献（只取一层）

Harness 的界面特征是「把 agent 的运行状态变成仪表盘」。这里**只借遥测与工具输出**，不借它的整体布局（那是另一种产品形态）：

| 借鉴点 | 落点 | 视觉手法 |
|---|---|---|
| 遥测读数带 | 状态栏右侧 + 检查器 `CONTEXT/TOKENS` 区 | mono 数字、右对齐、`telemetry` 青绿色（`#4EC9B0`）只用于「测量值」 |
| 工具调用 = 终端块 | 对话流中的工具卡 | 深色 `code` 底、等宽正文、左侧 2px 状态轨、右上 `exit 0` 胶囊 |
| 状态胶囊（pill） | 队列、桥、连接、压缩 | 10px mono、圆角 10、底色 `raised`/`accent-subtle` |
| 结构化输出优先 | 表格 / 列表 / diff 保持机器可读的对齐 | 表头 10px 大写、数字右对齐、行高 28 |

### 1.3 三条不可动的边界

1. **不新增功能，也不删功能**：本次是纯视觉与布局重排；所有动作仍走现有 `UiAction` 与 RPC 通道。
2. **不引入第二套主题系统**：配色以 `gpui-component` 的 `ThemeConfig`（JSON）形式落地，不写自定义颜色常量散落各处。
3. **不伪造状态**：所有遥测数字来自 RPC（`get_session_stats`/`get_state`）与桥扩展，界面不估算。

---

## 2. 设计令牌

### 2.1 栅格与关键尺寸

一律 4pt 栅格；只有发丝线用 1px。

| 名称 | 值 | 说明 |
|---|---|---|
| 窗口内容区 | 自适应 | 最小 860×600；标题栏由系统/自绘二选一（见 §4.1） |
| 标题栏 | 40 | 单行：左标题，右状态胶囊 |
| 侧栏宽 | 240（≥1240）／220（1000–1239） | 可折叠（`⌘B`） |
| 检查器宽 | 300（≥1240）／280（1000–1239） | 可折叠（`⌘J`） |
| 对话列最大宽 | 720 | 居中；左右各留 ≥24 内边距 |
| 对话列最小宽 | 480 | 触发「检查器下沉为抽屉」的阈值之一 |
| 状态栏 | 26 | 单行，mono 元数据 |
| 输入区 | 最小 68 / 最大 200 | 自动增高；含 chips 行与 footer 行 |
| 行高（正文） | 20 | 13px 字号 |
| 行高（mono） | 18 | 11.5px 字号 |
| 圆角 | 6（控件）／8（面板、对话框）／10（胶囊） | 与 `radius=6`、`radius.lg=8` 对齐 |

**断点**

| 宽度 | 侧栏 | 检查器 | 对话列 |
|---|---|---|---|
| ≥ 1240 | 240 常显 | 300 常显 | 720 居中 |
| 1000–1239 | 220 常显 | 280 常显 | 自适应 |
| 860–999 | 折叠（`⌘B` 抽屉式浮层，240 宽，带 1px 线） | 280 常显 | 自适应，最小 480 |
| < 860 | 折叠抽屉 | 改为底部抽屉（高 320，可拖拽） | 全宽，内边距 16 |

### 2.2 排版阶梯

字体：界面 `Inter`（缺失回退 `Segoe UI`），等宽 `JetBrains Mono` → `Cascadia Mono` → `Consolas`。落地时把 `font.family`/`mono_font.family` 写进主题 JSON，缺失时由 gpui 回退。

| Token | 字号/行高 | 字重 | 用途 |
|---|---|---|---|
| `label` | 10 / 14，字距 1.2 | 500 | 分区标题（SESSIONS、CONTEXT…）、角色标签（YOU、PI） |
| `caption` | 11 / 16 | 400 | 会话行第二行、字段说明 |
| `mono-sm` | 10.5 / 16 | 400 | 胶囊、表头、状态栏 |
| `mono` | 11.5 / 18 | 400 | 工具卡正文、路径、数字 |
| `body` | 13 / 20 | 400 | 对话正文 |
| `body-strong` | 13 / 20 | 600 | 内联强调、按钮文字 |
| `h2` | 15 / 22 | 600 | 对话框标题、面板标题 |
| `h1` | 17 / 24 | 600 | 空态标题、About 首行 |

数字统一 `font-variant-numeric: tabular-nums`（GPUI 里用 mono 字族实现等价效果）。

### 2.3 间距、描边、焦点

| Token | 值 | 用途 |
|---|---|---|
| `space.1 / 2 / 3 / 4 / 6 / 8` | 4 / 8 / 12 / 16 / 24 / 32 | 组件内边距、块间距 |
| `hairline` | 1px `border` | 所有分割线 |
| `rail` | 2px | 工具卡/选中行左侧状态轨 |
| `focus-ring` | 1px `accent`，外扩 2px | 仅键盘焦点可见（`:focus-visible` 语义，用 `focus_ring` token） |
| `shadow` | 无 | 除对话框/浮层外一律不用阴影（`shadow: false` 风格） |

### 2.4 配色（已用 WCAG 公式实测对比度）

设计意图：**中性冷灰 + 单一蓝强调 + 青绿遥测**。深色是主用色（开发者场景），浅色为对等实现。

#### 深色（默认）

| Token | Hex | 对 `bg` / `panel` | 用途 |
|---|---|---|---|
| `background` | `#16181D` | — | 窗口底色、对话区底 |
| `panel` | `#1B1E24` | — | 标题栏、侧栏、检查器、状态栏、工具卡底 |
| `raised` | `#22252B` | — | 输入框、按钮、胶囊、过滤框 |
| `border`（hairline） | `#2B2F37` | — | 所有 1px 线 |
| `foreground` | `#D5D9E0` | 12.54 / 11.79 | 正文 |
| `muted.foreground`（fg2） | `#A0A6B0` | 7.25 / 6.82 | 次要文字、按钮文字 |
| `muted.foreground` 弱（muted） | `#7C8493` | 4.72 / 4.44 | 标签、说明、时间戳 |
| `accent.background` | `#6A8DFF` | 5.81 / 5.46 | 强调：选中轨、光标、下划线、焦点环 |
| `accent-subtle` | `#232B44` | — | 选中行底、主按钮底 |
| `success` | `#5FBF8F` | 7.89 / 7.42 | 连接、exit 0、通过 |
| `warning` | `#D9A441` | 7.90 / 7.42 | 压缩、排队、待确认 |
| `danger` | `#E5646E` | 5.39 / 5.07 | 错误、exit≠0、删除 |
| `info` | `#5FB0D9` | 7.36 / 6.92 | 提示、follow-up 队列 |
| `telemetry` | `#4EC9B0` | 8.71 / 8.19 | 仅数字：token、cost、上下文百分比 |
| `code` | `#12141A` | — | 代码块、bash 输出底 |
| diff `+` / `-` | 底 `#1E3329` / `#3A2529`，字 `#8FD3A2` / `#E8A0A6` | ≥7 | 补丁行 |

#### 浅色

| Token | Hex | 对 `bg` / `panel` | 用途 |
|---|---|---|---|
| `background` | `#FAFAF8` | — | 窗口底（比纯白暖 1 度，像纸） |
| `panel` | `#F2F2EF` | — | 面板 |
| `raised` | `#FFFFFF` | — | 输入框、按钮、胶囊 |
| `border` | `#E2E2DD` | — | hairline |
| `foreground` | `#1F2328` | 15.12 / 14.08 | 正文 |
| `muted.foreground`（fg2） | `#5A6069` | 6.07 / 5.65 | 次要 |
| `muted.foreground` 弱 | `#666D74` | 5.02 / 4.68 | 标签 |
| `accent.background` | `#2D63E0` | 5.06 / 4.71 | 强调 |
| `accent-subtle` | `#E6ECFB` | — | 选中底 |
| `success` | `#2F7D4F` | 4.82 / 4.49 | |
| `warning` | `#8A5E00` | 5.46 / 5.09 | |
| `danger` | `#C0392B` | 5.20 / 4.85 | |
| `info` | `#2C6E91` | 5.36 / 5.00 | |
| `telemetry` | `#0F766E` | 5.24 / 4.88 | 数字 |
| `code` | `#F4F4F0` | — | 代码块 |

> 所有正文/标签色对两种底色都 ≥ 4.5:1（表中为实测值，脚本口径为 sRGB 相对亮度 WCAG 2.1）。`accent` 在深色下 5.81，浅色下 5.06，可安全承载 13px 文字；若只做 2px 轨/下划线，允许更低。

#### 语义映射（组件用哪一色）

| 界面元素 | 深色 → 浅色 |
|---|---|
| 窗口底 / 对话区 | `background` |
| 标题栏 / 侧栏 / 检查器 / 状态栏 / 工具卡 | `panel` |
| 输入框、按钮、chip、过滤框、分段标签未选中 | `raised` |
| 会话行选中 | 底 `accent-subtle` + 左轨 `accent` |
| 主按钮（Send） | 底 `accent-subtle`，字 `accent`，hover 底 `#2A3557`/`#D8E2FA` |
| 危险按钮/停止 | 字 `danger`，hover 底 `danger@12%` |
| 按钮 ghost hover | 底 `raised`，字 `foreground` |
| 状态点 | connected `success`、compacting `warning`、streaming 呼吸 `accent`、error `danger`、offline `muted` |
| 工具卡状态轨 | 运行 `accent`、成功 `success`、失败 `danger`、中止 `warning` |

---

## 3. 整体布局

### 3.1 主窗口（≥1240）

```
┌──────────────────────────────────────────────────────────────────────────────────────┐
│ ▢  Reverse the word pi three times  · 5 sessions      ● claude-sonnet-4-5  high  42% ctx   ＋ ⋯ ⚙ │ 40
├───────────────┬──────────────────────────────────────────────────┬───────────────────┤
│ SESSIONS    5 │ YOU                                              │ Session  Tree  Bash│
│ ┌───────────┐ │ Reverse the word pi three times                  │ ─────             │
│ │Filter …   │ │                                                  │ Model   sonnet-4-5│
│ └───────────┘ │ PI                                               │ Thinking      high│
│ ▎Reverse the… │ `pi` reversed is `ip`. Reversing it again gives  │ Steering       all│
│  now · 64 msg │ `pi`, and a third reversal returns `ip` — so the  │                   │
│  Bridge the…  │ answer is                                        │ CONTEXT           │
│  2m · 312 msg │ ip                                               │ ▓▓▓▓▓▓▓▓░░░░░░░░  │
│  Audit the…   │                                                  │ 42.1% · 86.4k/205k│
│  1h · 983 msg │ ┌────────────────────────────────────────────┐   │                   │
│  Hold prom…   │ ▎bash  cargo test --quiet        [ exit 0 ] │   │ TOKENS            │
│  yest · 128   │ │ running 64 tests …                         │   │ in        12,480  │
│               │ │ test result: ok. 64 passed; 0 failed       │   │ out        3,104  │
│ ───────────── │ │ $ 2 lines · 1.4 KB · 0.8s        copy      │   │ cache read 9,872  │
│ COMMANDS      │ └────────────────────────────────────────────┘   │ cost      $0.0214 │
│ /model        │                                                  │                   │
│ /compact      │ PI                                               │ TOGGLES           │
│ pi-gpui:sess… │ Three reversals: pi → ip → pi → ip▏              │ ◉ auto compaction │
│ pi-gpui:env   │                                                  │ ○ auto retry      │
│               │                                                  │                   │
│               │                                                  │ QUEUE             │
│               │                                                  │ (steer · 1)       │
│               │                                                  │ (follow-up · 1)   │
│               │                                                  │                   │
│               │                                                  │ [Compact…] [Abort]│
│               │                                                  │ BRIDGE            │
│               │                                                  │ private copy · -e │
│ ───────────── │ ┌────────────────────────────────────────────┐   │ v0.1.0 · pi 1.7.0 │
│ Run bash      │ │(queued · follow-up) (held · 2)             │   │                   │
│ Switch sess…  │ │ Explain why the third reversal matters     │   │                   │
│               │ │ Enter send · ⌃Enter queue · !cmd bash      │   │                   │
│               │ │                              cwd  pi-gpui  [Send ⏎]               │
├───────────────┴──────────────────────────────────────────────────┴───────────────────┤
│ ● connected · pi 1.7.0        steer · follow-up · bridge loaded     12.4k in · 3.1k out · $0.0214 · 64 msg │ 26
└──────────────────────────────────────────────────────────────────────────────────────┘
```

### 3.2 窄窗（860–999）：侧栏变抽屉

```
┌────────────────────────────────────────────────────────────────┐
│ ▢  Reverse the word pi three times        ● sonnet-4-5  high   │
├────────────────────────────────────────────────┬───────────────┤
│ YOU                                            │ Session  Tree │
│ Reverse the word pi three times                │ Model  sonnet │
│                                                │ CONTEXT ▓▓▓░░ │
│ PI                                             │ 42.1%         │
│ `pi` reversed is `ip` …                        │ TOKENS        │
│                                                │ in     12,480 │
│ ┌──────────────────────────────────────────┐   │ out     3,104 │
│ ▎bash  cargo test --quiet        [ exit 0 ]│   │ cost  $0.0214 │
│ │ test result: ok. 64 passed               │   │               │
│ └──────────────────────────────────────────┘   │ QUEUE (1)     │
│                                                │               │
│ ┌──────────────────────────────────────────┐   │ [Compact…]    │
│ │ Explain why the third reversal matters    │   │               │
│ │ Enter send                          [Send]│   │               │
├────────────────────────────────────────────────┴───────────────┤
│ ● connected · pi 1.7.0   steer · follow-up   12.4k in · $0.0214 │
└────────────────────────────────────────────────────────────────┘
   ⌘B：抽屉浮出侧栏（覆盖式，240 宽，左侧投影 1px 线）
```

### 3.3 < 860：检查器下沉

```
┌──────────────────────────────────────────┐
│ ▢  Session title        ● model  high    │
├──────────────────────────────────────────┤
│ 对话列（全宽，内边距 16）                 │
│ …                                        │
│ ┌──────────────────────────────────────┐ │
│ │ composer                             │ │
│ └──────────────────────────────────────┘ │
├──────────────────────────────────────────┤
│ 检查器抽屉（320 高，可拖拽，默认收起）    │
│ Session│Tree│Bash   …                   │
├──────────────────────────────────────────┤
│ ● connected   steer   12.4k in · 64 msg  │
└──────────────────────────────────────────┘
```

---

## 4. 区块规格

### 4.1 标题栏（40px）

| 元素 | 规格 |
|---|---|
| 容器 | `panel` 底，下边 1px `border`，左右内边距 16，垂直居中 |
| 图标 | 16×16 发丝线方框 + 内部 4×10 竖条（`muted`），纯装饰，标识「这是一个 pi 窗口」 |
| 标题 | 会话名，`body-strong` 13/600 `foreground`；无名时显示 cwd 末段 + `muted` 的「Untitled」；超长省略号（单行） |
| 副标 | `· N sessions` 11 `muted`，随桥可用性显示/隐藏 |
| 右侧状态胶囊 | 顺序：模型（accent 圆点 + mono 11）→ 思考级别（mono 11 fg2）→ 上下文百分比（mono 11 telemetry，<70% 中性、70–89% `warning`、≥90% `danger`）→ 三个图标按钮（＋ 新会话、⋯ 更多、⚙ 设置），各 22×20 `raised` 底、hover 提亮 |
| 交互 | 双击标题 = 重命名（打开现有 `Rename` 对话框）；右键标题 → 命令面板的「会话」分组 |

### 4.2 侧栏（240/220）

四段式，从上到下：**会话区（可滚动，弹性）→ 分隔线 → 命令区（可滚动，弹性）→ 分隔线 → 两个动作**。

| 元素 | 规格 |
|---|---|
| 分区头 | `label` 10/500/字距 1.2 `muted`；右侧计数 `mono-sm` `muted`；`＋`、`⟳` 两个 20×20 ghost 图标按钮（`NewSessionFrom`、`Refresh`），tooltip 带键位 |
| 过滤框 | 26 高，`raised` 底，1px `border`，圆角 5，内边距 10；聚焦时 1px `accent` 环；占位 `Filter sessions` |
| 会话行 | 34 高（两行文本）；主行 `body` 12/20 `fg2`（选中 `foreground`），次行 `mono 9.5` `muted`：`{now / 2m / 1h / 3d} · {n} msg · {cwd 末段}`；选中态：底 `accent-subtle` + 左 2px `accent` 轨；hover：底 `raised`；当前会话名前加 `•` |
| 会话区容器 | `max_h 240`，溢出滚动（细滚动条 4px，hover 变 6px，`scrollbar.thumb` = `#3A3F49`） |
| 命令行 | 28 高，`mono 11.5` `fg2`；hover 底 `raised` + 右侧出现「⏎」提示；点击 = 直接把 `/name` 插入输入框（保持现有行为），`⌘⏎` = 立即执行 |
| 底部动作 | 两条 28 高 ghost 行：`Run bash`、`Switch session…`，右侧各带 `⌘⇧B`、`⌘⇧V` 提示 |
| 空态（桥不可用） | 会话区显示 `muted` 两行说明 + 当前 `session_file`（mono 10，可点复制），不显示过滤框 |

### 4.3 对话列

核心原则：**没有气泡、没有卡片框、没有头像**。一条消息 = 左侧 44px 宽的角色槽 + 右侧内容。

| 元素 | 规格 |
|---|---|
| 角色标签 | 槽内 `YOU` / `PI` / `TOOL`，`label` 10 `muted`，与正文首行基线对齐；用户消息的标签在深色下可用 `fg2` 以便快速扫描 |
| 用户消息 | `body` 13/20 `foreground`；上下间距 16；不加底色；若含图片，图片行在文字下，缩略 96×96、圆角 6、1px 线，hover 出「打开」 |
| 助手消息 | 同上；markdown 渲染规则：段落 8 间距、列表缩进 20、引用左 2px `border` + 内边距 12、行内代码 `code` 底 3px 圆角 mono 11.5 |
| 流式光标 | 2×14 `accent`，1s 呼吸（`motion` 用主题 token；不可用时静态）；`isStreaming` 时状态栏同步呼吸点 |
| 推理块 | `<details>` 式折叠：头行 mono 10.5 `muted`「thinking · 1.2s」，默认收起，展开正文 `muted` 13/20，左侧 1px `border` |
| 工具调用卡 | 见 §5.1 |
| 工具结果（图片） | 最大宽 480、圆角 6、1px 线，下方 mono 10 `muted` 尺寸信息 |
| 压缩分隔 | 全宽 1px `border` + 居中 `mono-sm` `muted` pill：「compacted · 42.1% → 12.0%」 |
| 运行态占位 | 助手槽位出现三行骨架（`raised` 底 12 高圆角 3，透明度 40%，1.4s 脉冲），直到 `message_start` |
| 滚动 | 贴底时自动跟随；用户上滚即脱离，右下出现「↓ 最新」圆形按钮（28×28，`raised` 底），点击回底并恢复跟随 |

行宽与留白：正文最大 720、左右 24；代码块可宽到 100%（仍受 720 约束），超宽横向滚动（滚动条 6px）。

### 4.4 输入区

```
┌────────────────────────────────────────────────────────────┐
│ (queued · follow-up) (held · 2) (img · 1 ×)                │  chips 行（有内容才出现）
│ Explain why the third reversal matters▏                    │  文本域 68–200
│ Enter send · ⌃Enter queue · !cmd bash        cwd pi-gpui   │  footer 20
│                                              [ Send ⏎ ]    │  按钮右对齐
└────────────────────────────────────────────────────────────┘
```

| 元素 | 规格 |
|---|---|
| 容器 | `panel` 底、1px `border`、圆角 8；上下 12、左右 12；聚焦时整框 1px `accent`（不做外发光） |
| chips 行 | 高 24、间距 8；`queued · steer` 用 `info@14%` 底 + `info` 字；`queued · follow-up` 用 `warning@14%` + `warning`；`held · n` 用 `raised` + `accent` 字；图片 chip 带 12×12 缩略与 `×` |
| 文本域 | 无边框无底色（融入面板），`body` 13/20，占位 `muted`；`min_h 68 / max_h 200`，超出滚动 |
| footer 左 | `mono-sm` 10.5 `muted`：`Enter send · ⌃Enter queue · !command bash`；随修饰键动态变化（按住 ⌘ 时显示 `⌘⏎`） |
| footer 中 | `mono-sm` 10.5 `muted`：`cwd {末段}`，tooltip 显示全路径 |
| Send 按钮 | 28 高、右对齐；`accent-subtle` 底 + `accent` 字；流式中变为 `Stop ⏹`（`danger` 字），副按钮 `Queue` 出现 |
| 状态相关 | 压缩中：边框 `warning`，footer 变为「Compaction running — Enter queues locally」；断连：边框 `danger` + footer「Disconnected — ⌘R to retry」 |

### 4.5 检查器（300/280）

> 2026-12-06 更新：本规格的 Tree 面板已落到主界面顶部的「对话 / 轨迹」两个 Tab（`src/app/panes.rs::view_tabs` / `::trajectory`），检查器只保留 Session / Bash。下文中把 Tree 当作第三段标签的描述按此理解。

三段标签（Session / Tree / Bash）用 `Tab` 语义：文字 12，选中 `foreground` + 2px `accent` 下划线；未选中 `muted`；下划线横贯区宽（1px `border`）。

**Session 面板**

| 区块 | 内容 | 规格 |
|---|---|---|
| 基本 | `Model` / `Thinking` / `Steering` / `Follow-up` / `Session` / `File` / `Messages` | 左 `muted` 11，右 mono 11 `fg2`；行高 22；值超长省略（hover tooltip 全文） |
| CONTEXT | 6 高通槽 + `42.1% · 86.4k / 205k` | 槽底 `raised`，填充 `accent`；≥70% 填 `warning`，≥90% `danger`；数字 `telemetry` |
| TOKENS | in / out / cache read / cache write / cost | 同基本行；cost 用 `telemetry`；数字右对齐 |
| TOGGLES | auto compaction / auto retry | 26×15 胶囊开关，开 = `accent` 底 + 白点，关 = `raised` + `muted` 点；切换中显示 12px 旋转指示（等待 `get_state` 回填） |
| QUEUE | steer n / follow-up n / held n | 三个 pill；点击展开为列表（每项 24 高，mono 10.5，右侧 `×` 可删除暂存项） |
| ACTIONS | `Compact…` `Abort retry` `Retry last turn`（若 RPC 支持） | 26 高 `raised` 按钮，等宽 8 间距，两列网格 |
| STATS | user/assistant/tool 计数、耗时 | 折叠区，默认收起 |
| BRIDGE | `private copy · -e` / `global` / `not loaded` | mono 10；右侧动作文字 `install`/`remove`（accent 链接） |

**Tree 面板**

纵向树，行 24 高，缩进 12/层，左侧引导线 1px `border`；节点：`•` 用户 / `▸` 助手 / `⚙` 工具 / `⤷` 分支摘要；当前叶子行底 `accent-subtle` + 左轨；点击行 = 聚焦并滚动到对话对应位置；hover 出现 `fork` 小按钮（28×20）。

**Bash 面板**

`code` 底终端块，mono 11.5/18，内边距 12；行前缀 `$` `muted`；右上 `⏹ Abort`（`AbortBash`）；底部 `mono 10 muted`：`bash-123 · 0.8s · exit 0`。

### 4.6 状态栏（26px）

| 位置 | 内容 |
|---|---|
| 左 | 状态点（8px 圆）+ `connected`/`offline`/`compacting`/`thinking` + `· pi {version}`（版本来自 CLI 探测，缺失则不显示） |
| 中 | 模式与提示：`steer · follow-up`、`bridge loaded`、压缩中 `compacting 42%`、队列 `2 queued`；这些用 10px `muted`，最多 3 项，超出折叠为 `+2` |
| 右 | mono 10.5 `muted` + `telemetry` 数字：`12.4k in · 3.1k out · $0.0214 · 64 msg`；窄窗只保留 `$` 与 `in` |
| 点击 | 右区点击 = 切到检查器 Session 并把 CONTEXT/TOKENS 高亮 1 次（视觉反馈，不改状态） |

### 4.7 命令面板（新增视觉组件，非新功能）

> **2026-12-06 现状更新**：命令入口已经实现，但形态与本节设想不同——按“TUI 的聊天框能力回到聊天框”的要求，它现在是输入框上方的**内联菜单**：输入 `/` 即按名字/描述过滤 pi 的命令（`get_commands`）与客户端内置命令（`/new`、`/model`、`/compact`、`/settings` …），`Enter` 取第一行，点击任一行执行；输入 `@` 是同一位置的文件菜单。第 7 节表格里的“标题栏入口”因此已移除：标题栏只留会话名、模型·思考级别、上下文与主题/面板开关。



`⌘K` 打开；居中、顶部 96、宽 560、最大高 480；`raised` 底 + 1px 线 + 圆角 8（唯一允许阴影处：`0 8 24 rgba(0,0,0,.35)`）。

- 输入行 40：mono 13，占位 `Run a command…`
- 结果行 32：左图标（`/` 命令、`⇄` 会话、`⚙` 动作、`⇅` 模型），主文 13，右侧 mono 10 `muted` 快捷键或来源（`command`/`session`/`action`）
- 分组标题 10 `muted`
- 数据源：`get_commands` 的扩展/提示词/技能命令 + 本地 `UiAction` + 会话列表；技能命令显示 `skill:` 前缀已被剥掉，右侧标注 `skill`

**它替代的不是功能，而是散落的入口**：模型选择、思考级别、会话切换、导出、重命名、设置、About、Stats、桥安装/移除都进面板；对话框仍保留（面板只是更快的那条路）。

### 4.8 对话框（12 个现有 + 4 个扩展 UI）

统一外壳：宽 520（`about` 560、`stats` 640）、`panel` 底、1px 线、圆角 8、无阴影或极轻；标题 15/600 + 右上 `×`；内容区上下 20/左右 20；footer 1px 顶线 + 右对齐按钮（ghost 取消 + primary 确认）；`Esc` 关闭、`Enter` 确认、首个输入框自动聚焦（现用 `Cell::new(true)` 实现，保留）。

| 对话框 | 新样式要点 |
|---|---|
| Stats | 640 宽；两列布局；数字全 mono + 右对齐；上下文条复用 CONTEXT 组件 |
| About | 560 宽；键值行 22 高；`MCP SERVERS`/`CREDENTIALS`/`SETTINGS` 分区标题用 `label`；`SKILLS` 与 `COMMANDS` 合成一栏「COMMANDS & SKILLS」，技能行右侧 `skill` 徽章；顶部放 `h1` About + mono 版本行 |
| Model / Thinking | 列表行 30 高，选中底 `accent-subtle` + 左轨；右侧显示 `context 205k · $3/$15`（mono 10） |
| Compact | 说明 12 `muted` + 输入 3 行；按钮 `Compact` |
| Bash | 命令输入 mono 13 + 提示「`!cmd` 也可以直接发」；`excludeFromContext` 解释一行 |
| Attach | 文件路径输入 + 「从剪贴板」按钮；已选图片预览 96 高 |
| Rename / Switch / New session / Fork | 单输入 + 说明；路径类输入用 mono 12 |
| Export | 输出路径 mono 12 + `Open`/`Reveal` 两个次按钮 |
| 扩展 UI（select/confirm/input/editor） | 复用同一外壳；`select` 选项行 30，`confirm` 正文 13，`editor` 文本域 8 行；带 12s 超时进度细线（现有 `timeout` 定时器） |

### 4.9 横幅与 toast

- **Banner**：标题栏下 32 高全宽条，左侧 3px 状态色，底为状态色 10% 混合；文案 12；右侧 `×`；同一时刻最多 1 条，新条目替换旧条目并在右侧标注 `+1`。
- **Toast**：右下角、宽 320、`raised` 底 + 1px 线、圆角 6；3s 自动消失；用于复制成功、导出完成、重连成功。
- **错误**：不走 toast，走 Banner（`danger`），保留原文 + `Reconnect` 动作。

---

## 5. 组件规格

### 5.1 工具调用卡（最重要的自定义组件）

```
┌──────────────────────────────────────────────────────────────┐
▎bash  cargo test --quiet                          [ exit 0 ]  │ 头行 24
├──────────────────────────────────────────────────────────────┤
│ running 64 tests …                                           │ 正文 mono 11.5
│ test result: ok. 64 passed; 0 failed; finished in 0.02s      │
│ $ 2 lines · 1.4 KB · 0.8s                          copy      │ 脚行 20
└──────────────────────────────────────────────────────────────┘
```

| 部分 | 规格 |
|---|---|
| 容器 | `panel` 底、1px `border`、圆角 6；左 2px 状态轨（运行 `accent` 脉冲 / 成功 `success` / 失败 `danger` / 中止 `warning`） |
| 头行 | 24 高：工具名 mono 11 `fg2`，参数单行 mono 11 `muted`（超长省略）；右侧状态胶囊 18 高 10px mono（`exit 0` / `exit 1` / `ran 0.8s` / `aborted`） |
| 正文 | 默认最多 6 行，超出显示「显示全部（+N 行）」文字按钮；`code` 底 12 内边距，mono 11.5/18；ANSI 颜色映射到 `success/warning/danger/info` + `muted` |
| 脚行 | 20 高：`$ n lines · size · duration`（mono 10 `muted`），右 `copy`（hover 才出现） |
| 折叠 | 点击头行折叠/展开；折叠时头行右侧显示 `+N lines` |
| diff 型工具 | 若结果含补丁，正文改为 diff 视图：行号槽 32 宽 mono 10 `muted`，`+`/`-` 行用 §2.4 的 diff 底色，`@@` 行 `accent` 10 |

### 5.2 代码块 / 表格 / 列表 / 引用

| 元素 | 规格 |
|---|---|
| 代码块 | `code` 底、圆角 6、内边距 12、mono 11.5/18；顶部无标题栏，右上悬浮 `copy`（hover 出现，`raised` 28×20）；横向滚动 6px |
| 行内代码 | `code` 底、3 圆角、内边距 2/5、mono 11.5 |
| 表格 | 表头 10 `muted` 大写 + 1px 底 线；行高 28；斑马纹不用色块，只用行间 1px `border@40%`；数字列右对齐 mono |
| 列表 | `•` 用 `accent` 8px 圆点或 `muted` 短横；缩进 20；嵌套缩进 16 |
| 引用 | 左 2px `border`、内边距 12、`fg2` |
| 链接 | `link` 色（深 `#6A8DFF` / 浅 `#2D63E0`），hover 下划线 |

### 5.3 会话行 / 命令行 / 树节点

| 组件 | 高 | 选中 | hover | 说明 |
|---|---|---|---|---|
| 会话行 | 34 | `accent-subtle` + 2px 轨 | `raised` | 两行：标题 + mono 元数据 |
| 命令行 | 28 | `accent-subtle` + 2px 轨 | `raised` + `⏎` | mono 11.5 |
| 树节点 | 24 | `accent-subtle` + 2px 轨 | `raised` + `fork` | 引导线 1px，缩进 12/层 |

### 5.4 按钮与控件

| 类型 | 规格 |
|---|---|
| primary | 28 高，`accent-subtle` 底 + `accent` 字，圆角 5，hover 底加深 6%，按下缩进 1px |
| ghost | 无底，`fg2` 字，hover `raised` 底 + `foreground` 字 |
| 图标按钮 | 22×20，`raised` 底（hover 提亮），图标 14，tooltip 必带 |
| 分段标签 | 见 §4.5；等价 `Tab` 语义 |
| 开关 | 26×15，开 `accent` / 关 `raised`，点 11 |
| 输入 | 26/32 高，`raised` 底，1px `border`，聚焦 1px `accent` |
| 滚动条 | 4px（hover 6px），thumb `#3A3F49`/`#C9CAC4`，无箭头 |

### 5.5 空态与加载

| 场景 | 视觉 |
|---|---|
| 无会话（桥可用） | 居中 `muted`「No sessions in this store yet.」+ 次行「Start one with ＋」 |
| 桥不可用 | 会话区两行说明 + 当前 `session_file`（mono 10）；不显示过滤框与刷新按钮 |
| 未连接 | 对话区替换为居中卡片：`danger` 状态点 + 「Not connected」+ `Reconnect ⌘R` + 最近一次错误原文（mono 11） |
| 加载历史 | 顶部 2px `accent` 进度条 + 对话区骨架 3 行 |
| 压缩中 | 输入框 `warning` 边框 + footer 文案；检查器 CONTEXT 条变为 `warning` 斜纹（用 6px 通槽 + 30% 透明度条纹） |

---

## 6. 交互与键盘

### 6.1 键盘映射（现有快捷键保留，新增两个）

| 键 | 动作 | 备注 |
|---|---|---|
| `Enter` | 发送（Send） | 流式中 = steer |
| `⌃Enter` / `Alt+Enter` | 排队（FollowUp） | 与 TUI 语义一致 |
| `Esc` | 停止（Stop：`clear_queue` → `abort` 串行） | 流式中；否则关闭对话框/面板 |
| `⌘K` | 命令面板 | 新增；`⌘⇧P` 同义 |
| `⌘N` | 新会话 | 保留 |
| `⌘R` | 重连（`Reconnect`） | 保留；面板中也可 |
| `⌘B` / `⌘J` | 切换侧栏 / 检查器 | 保留 |
| `⌘T` | 刷新（`Refresh`） | 保留 |
| `⌘⇧M` / `⌘⇧V` | 模型 / 思考级别 | 保留；面板同功能 |
| `⌘⇧B` / `⌘⇧V` | Run bash / Switch session | 与侧栏底部一致（若冲突，`⌘⇧V` 给 Switch，Bash 用 `⌘⇧K`） |
| `⌘⇧C` | 复制最后回复 | `CopyLastReply` |
| `Tab` / `⇧Tab` | 焦点环依次移动 | 焦点环 1px `accent` |
| `↑`（输入框空时） | 取回上一条希望编辑的消息 | 后续可选 |

### 6.2 状态与反馈规则

1. **乐观态必须可见但不假装完成**：控制类操作（Steering/Follow-up/重命名）按钮进入 `loading`，值保持旧值，直到 `get_state` 回填；失败则恢复旧值 + Banner。
2. **压缩暂存**：`compacting` 时输入 → 本地 `held` 队列（chip 出现），`compaction_end` 后按序重投；会话切换丢弃并提示。
3. **流式**：`message_update` 增量渲染，光标呼吸；`agent_settled` 才把状态点从 streaming 改回 idle。
4. **扩展 UI**：`select/confirm/input/editor` 用统一对话框，12s 超时进度线；`notify` 走 Banner，`setStatus` 走状态栏中段，`setWidget` 走检查器底部折叠区。
5. **错误**：所有 RPC 失败走 Banner（含请求名与原文），不弹窗。

---

## 7. 功能完整性对照表

> 列「现位置」= 当前代码里的落点；「新位置」= 本设计中的位置。**没有任何一项被删除**。

### 7.1 全局与外壳

| 功能（`UiAction`） | 现位置 | 新位置 | 交互变化 |
|---|---|---|---|
| ToggleTheme | 侧栏底/About | 标题栏 `⚙` 菜单 + 命令面板 | 无 |
| ToggleSidebar | `⌘B` | 同 | 窄窗改为抽屉 |
| ToggleInspector | `⌘J` | 同 | <860 变为底部抽屉 |
| Settings（打开设置对话框/入口） | 侧栏底/标题栏 | 标题栏 `⚙` + 面板 | 保持对话框 |
| About | 侧栏底 | 面板 + `⚙` 菜单 | 视觉重排（§4.8） |
| Stats | 侧栏底 | 面板 + 状态栏右区点击 | 640 宽两列 |
| Reconnect | 侧栏底/Banner | 状态栏左区（点状态点）+ Banner | 新增点击态 |
| Refresh | `⌘T` | 侧栏会话区 `⟳` + 面板 | 不变 |
| InstallBridge / RemoveBridge | About 按钮 | About 底部 + BRIDGE 行右侧链接 | 不变 |

### 7.2 会话

| 功能 | 现位置 | 新位置 | 交互变化 |
|---|---|---|---|
| 会话列表 + 过滤 | 侧栏（`session_filter`） | 侧栏会话区（过滤框 + 行） | 行高 34、两行元数据、选中轨 |
| 切会话（SwitchSession） | 侧栏/`⌘⇧V` | 会话行点击 + 面板 + 底部动作 | 路径对话框保留 |
| 新建会话（NewSession） | `⌘N` | 标题栏 `＋` + 面板 | 不变 |
| 从会话派生（NewSessionFrom） | 侧栏 `＋` | 侧栏 `＋`（长按/右键 = from） | 入口合并，功能保留 |
| Fork / Clone | 检查器 Tree / 侧栏 | Tree 面板行 hover `fork` + 面板 | 不变 |
| 重命名（Rename） | 标题/About | 双击标题 + 面板 | 内联→对话框仍用对话框（避免误触） |
| ExportHtml / OpenExportFile / RevealExportFile | 侧栏/About | 面板「导出」分组 + 右侧 `Reveal` | 不变 |
| LoadEntries | 检查器 | Tree 面板刷新 | 不变 |

### 7.3 对话与输入

| 功能 | 现位置 | 新位置 | 交互变化 |
|---|---|---|---|
| 发送 / 排队 | 输入区 | 同 | Send 按钮 + `⌃Enter` |
| Stop / ClearQueue | 输入区 | 同 + `Esc` | Stop = 串行 `clear_queue`→`abort`（不变） |
| 压缩暂存（held） | chips + 检查器 QUEUE | 同 | QUEUE 可展开、可删除单项 |
| AttachImage | 输入区 `＋` | 同 | chip 缩略 96 |
| Bash（`!cmd` / 对话框） | 输入区 / 对话框 | 同 + `⌘⇧K` | 底部动作 `Run bash` 保留 |
| AbortBash | 检查器 Bash | Bash 面板右上 | 不变 |
| CopyLastReply | 侧栏 | 状态栏右区 + `⌘⇧C` | 新增状态栏入口 |

### 7.4 模型与上下文

| 功能 | 现位置 | 新位置 | 交互变化 |
|---|---|---|---|
| PickModel / CycleModel | 侧栏/`⌘⇧M` | 标题栏模型胶囊点击 → 面板「模型」 | 标题栏成为主入口 |
| PickThinking / CycleThinking | 侧栏/`⌘⇧V` | 标题栏思考级别点击 | 同上 |
| Settings（steering/follow-up 模式） | 检查器 | Session 面板 + Title 菜单 | 保留 |
| Compact | 检查器/侧栏 | 检查器 ACTIONS + 面板 | 不变 |
| AbortRetry | 检查器 | 检查器 ACTIONS | 不变 |
| 上下文/token/cost | 检查器 + 状态栏 | 同（视觉重做） | 数字 mono + telemetry |

### 7.5 检查器三 Tab 内的既有内容

| Tab | 现有内容 | 新设计 |
|---|---|---|
| Session | Model/Thinking/Steering/Follow-up/状态/统计/开关/QUEUE/桥 | 见 §4.5（分组 + 进度条 + pill） |
| Tree | 树 + 叶子高亮 + 点击定位 | 引导线、图标、hover fork |
| Bash | 输出 + Abort | 终端块样式、时长/退出码脚行 |

### 7.6 扩展与桥

| 功能 | 现位置 | 新位置 |
|---|---|---|
| 扩展 UI `select/confirm/input/editor` | 对话框 | 统一外壳（§4.8） |
| `notify` / `setStatus` / `setWidget` / `setTitle` | Banner / 状态栏 / 折叠区 | 同，但按状态色区分 |
| 桥会话/环境数据 | 侧栏 + About | 同（会话行、About 三个分区） |
| CLI 事实（版本/MCP/凭据） | About | About + 状态栏 `pi 1.7.0` |

**核对结果**：35 个 `UiAction` 全部有落点；12 个对话框全部保留；3 个检查器 Tab 全部保留；扩展 UI 4 类对话框 + 4 类 fire-and-forget 全部保留。唯一「位置变化」是入口从侧栏底部/检查器迁到**输入框内联菜单**（`/` 与 `@`）与状态栏，标题栏因此只剩状态展示。

---

## 8. 实施计划

### 8.1 阶段与文件

| 阶段 | 内容 | 文件 |
|---|---|---|
| P0 主题 | 写两套 `ThemeSet` JSON；应用启动时加载 | 新增 `themes/pi-gpui-zed.json`；`src/app/mod.rs`（`init` 处）；`src/app/actions.rs:110`（`Theme::change` 处换成按名字应用） |
| P1 外壳 | 标题栏、侧栏、状态栏重排（去掉粗边框、统一 hairline、胶囊化） | `src/app/panes.rs`（`header` / `sidebar` / `status_bar`）、`src/app/mod.rs`（`Render` 布局与断点） |
| P2 对话流 | 角色槽 + 无气泡排版、流式光标、骨架、工具卡组件化 | `src/app/cards.rs`（工具卡/diff/代码块）、`src/app/conversation*`（渲染处）、`src/app/panes.rs`（`transcript`） |
| P3 输入区 | chips 行、footer、Send/Stop 双态 | `src/app/panes.rs`（`composer_view`）、`src/model/policy.rs`（不动逻辑，仅取状态） |
| P4 检查器 | 分段标签、CONTEXT 条、TOGGLES、QUEUE 展开 | `src/app/panes.rs`（`inspector` 及各 tab）、`src/app/transport.rs`（无需改逻辑） |
| P5 对话框与面板 | 12 个对话框统一外壳；新增命令面板 | `src/app/dialogs.rs`、新增 `src/app/palette.rs` |
| P6 打磨 | 焦点环、滚动条、动效、空态、断点 | 全局 |

### 8.2 主题落地方式（gpui-kit 0.12 实测 API）

1. 主题 JSON 的结构是 `ThemeSet { name, author, url, themes: [ThemeConfig] }`，颜色键是点号扁平键（`"background": "#16181D"`、`"accent.background": "#6A8DFF"`、`"mono_font.size": 11`），`ThemeConfig` 还支持 `"font.size"`、`"radius"`、`"radius.lg"`、`"shadow"`（`gpui-component-0.12.0/src/theme/schema.rs:25-95`）。
2. 加载：`ThemeRegistry::watch_dir(dir, cx, on_load)` 或 `registry.load_themes_from_str(json)`（`src/theme/registry.rs:112`、`:178`）。
3. 应用：`Theme::change(ThemeMode::Dark, None, cx)` 只切模式；选中具名主题用 `Theme::edit(cx, true, |theme| theme.apply_config(&cfg))`，其中 `cfg: Rc<ThemeConfig>` 来自 `ThemeRegistry::global(cx).themes()[name]`（`ThemeConfig::apply_config` 在 `schema.rs:1082`，`Theme::change` 内部即 `Theme::edit`，`mod.rs:419`）。`Theme` 还带 `tokens: ThemeTokens`（`mod.rs:169`），可用于放 `telemetry` 这类自定义语义色。
4. 颜色用 `Theme::global(cx).colors.*`（`accent`、`background`、`border`、`sidebar`、`title_bar`、`status_bar`、`muted_foreground` 等），**组件里禁止再写 hex**；`telemetry` 这类自定义语义色没有官方槽位时，写进 `Theme::tokens` 或本仓库自己的 `util::Palette`（只从 `Theme` 派生，不新增配置源）。

### 8.3 尺寸与断点

`Render for PiApp` 里用 `window.viewport_size().width` 计算 `Layout { Wide, Compact, Narrow }`，据此决定侧栏/检查器是否常显；折叠状态放在 `PiApp`（不进 pi 会话状态）。

### 8.4 风险

| 风险 | 处理 |
|---|---|
| `ThemeConfig` 键名与版本差异 | 先写最小可用 JSON（background/foreground/border/accent/muted/primary/sidebar/title_bar/status_bar/mono），用 `load_themes_from_str` 校验后再补全 |
| 自定义组件（工具卡/命令面板）工作量 | 先做只读渲染（工具卡）+ 列表式面板；交互复用现成 `Button`/`Input`/`List` |
| 断点下功能丢失 | §7 的对照表作为验收基线，逐项勾选 |
| 与 `gpui-kit` 未来版本冲突 | 主题走 JSON、尺寸走本地 `Layout`，不 fork 组件库 |

---

## 9. 验收清单

- [ ] 全部 35 个 `UiAction` 在 §7 对应位置可用（键盘 + 鼠标各一遍）
- [ ] 12 个对话框 + 4 类扩展 UI 对话框外观统一，`Esc`/`Enter` 行为一致
- [ ] 会话列表、过滤、刷新、切换、Fork/Clone、重命名、导出全部可用
- [ ] 压缩期间输入进 `held` 并在结束后按序重投；切会话时丢弃并提示
- [ ] 控制类操作（steering/follow-up/rename）不出现「乐观完成」：失败恢复旧值
- [ ] 遥测数字全部来自 RPC/桥扩展（代码审查：无本地估算）
- [ ] 深/浅两套主题在 ≥1240 / 1000 / 860 / <860 四档均无裁切、无重叠
- [ ] 正文与标签对比度 ≥ 4.5:1（§2.4 数值）
- [ ] 焦点环只在键盘导航时出现，Tab 顺序符合阅读顺序
- [ ] `cargo fmt --check`、`cargo clippy --all-targets`、`cargo test` 全绿

---

## 附录 A：主题 JSON 草案

> 键名以 `ThemeConfigColors` 的 `serde(rename)` 为准；缺失键会回退默认值，因此可分批补齐。

```json
{
  "name": "pi-gpui Zed",
  "author": "pi-gpui",
  "themes": [
    {
      "name": "pi-gpui Zed Dark",
      "mode": "dark",
      "is_default": true,
      "font.size": 13,
      "mono_font.size": 11.5,
      "radius": 6,
      "radius.lg": 8,
      "shadow": false,
      "colors": {
        "background": "#16181D",
        "foreground": "#D5D9E0",
        "border": "#2B2F37",
        "caret": "#6A8DFF",
        "selection.background": "#232B44",
        "ring": "#6A8DFF",
        "muted.background": "#1B1E24",
        "muted.foreground": "#7C8493",
        "accent.background": "#6A8DFF",
        "accent.foreground": "#16181D",
        "primary.background": "#6A8DFF",
        "primary.hover.background": "#7E9CFF",
        "primary.active.background": "#5B7EF0",
        "primary.foreground": "#16181D",
        "secondary.background": "#22252B",
        "secondary.hover.background": "#2A2E36",
        "secondary.active.background": "#31353E",
        "secondary.foreground": "#D5D9E0",
        "danger.background": "#E5646E",
        "danger.foreground": "#16181D",
        "warning.background": "#D9A441",
        "warning.foreground": "#16181D",
        "success.background": "#5FBF8F",
        "success.foreground": "#16181D",
        "info.background": "#5FB0D9",
        "info.foreground": "#16181D",
        "button.background": "#22252B",
        "button.hover.background": "#2A2E36",
        "button.active.background": "#31353E",
        "button.foreground": "#D5D9E0",
        "sidebar.background": "#1B1E24",
        "sidebar.border": "#2B2F37",
        "sidebar.foreground": "#A0A6B0",
        "sidebar.accent.background": "#232B44",
        "sidebar.accent.foreground": "#D5D9E0",
        "title_bar.background": "#1B1E24",
        "title_bar.border": "#2B2F37",
        "status_bar.background": "#1B1E24",
        "status_bar.border": "#2B2F37",
        "popover.background": "#22252B",
        "popover.foreground": "#D5D9E0",
        "input.border": "#2B2F37",
        "link": "#6A8DFF",
        "link.hover": "#7E9CFF",
        "link.active": "#5B7EF0",
        "scrollbar.thumb.background": "#3A3F49",
        "scrollbar.thumb.hover.background": "#4A505C",
        "group_box.background": "#1B1E24",
        "group_box.foreground": "#D5D9E0",
        "code.background": "#12141A",
        "code.foreground": "#D5D9E0"
      }
    },
    {
      "name": "pi-gpui Zed Light",
      "mode": "light",
      "font.size": 13,
      "mono_font.size": 11.5,
      "radius": 6,
      "radius.lg": 8,
      "shadow": false,
      "colors": {
        "background": "#FAFAF8",
        "foreground": "#1F2328",
        "border": "#E2E2DD",
        "caret": "#2D63E0",
        "selection.background": "#E6ECFB",
        "ring": "#2D63E0",
        "muted.background": "#F2F2EF",
        "muted.foreground": "#666D74",
        "accent.background": "#2D63E0",
        "accent.foreground": "#FFFFFF",
        "primary.background": "#2D63E0",
        "primary.hover.background": "#3A6FE8",
        "primary.active.background": "#2554C4",
        "primary.foreground": "#FFFFFF",
        "secondary.background": "#FFFFFF",
        "secondary.hover.background": "#F5F5F2",
        "secondary.active.background": "#EBEBE6",
        "secondary.foreground": "#1F2328",
        "danger.background": "#C0392B",
        "danger.foreground": "#FFFFFF",
        "warning.background": "#8A5E00",
        "warning.foreground": "#FFFFFF",
        "success.background": "#2F7D4F",
        "success.foreground": "#FFFFFF",
        "info.background": "#2C6E91",
        "info.foreground": "#FFFFFF",
        "button.background": "#FFFFFF",
        "button.hover.background": "#F5F5F2",
        "button.active.background": "#EBEBE6",
        "button.foreground": "#1F2328",
        "sidebar.background": "#F2F2EF",
        "sidebar.border": "#E2E2DD",
        "sidebar.foreground": "#5A6069",
        "sidebar.accent.background": "#E6ECFB",
        "sidebar.accent.foreground": "#1F2328",
        "title_bar.background": "#F2F2EF",
        "title_bar.border": "#E2E2DD",
        "status_bar.background": "#F2F2EF",
        "status_bar.border": "#E2E2DD",
        "popover.background": "#FFFFFF",
        "popover.foreground": "#1F2328",
        "input.border": "#E2E2DD",
        "link": "#2D63E0",
        "link.hover": "#3A6FE8",
        "link.active": "#2554C4",
        "scrollbar.thumb.background": "#C9CAC4",
        "scrollbar.thumb.hover.background": "#B4B5AF",
        "group_box.background": "#F2F2EF",
        "group_box.foreground": "#1F2328",
        "code.background": "#F4F4F0",
        "code.foreground": "#1F2328"
      }
    }
  ]
}
```

> `code.background` / `code.foreground` 若不在 `ThemeConfigColors` 的键集合中，请删掉这两行，并改由本仓库的 `util::Palette`（从 `Theme` 派生）提供。

## 附录 B：视觉参考

| 文件 | 内容 |
|---|---|
| `docs/ui-redesign-mockup-dark.svg` | 深色主窗口 1240×940：标题栏 / 侧栏 / 对话列（含工具卡、流式光标）/ 输入区（含 chips）/ 检查器 / 状态栏 + 底部色板 |
| `docs/ui-redesign-mockup-light.svg` | 同版式的浅色版本（同一套栅格与字号，只换色板） |

两个 SVG 底部都有一条色板：`bg / panel / raised / hairline / fg / fg2 / muted / accent / success / warning / danger / info / telemetry / accent-sub / code`，可直接用取色器核对 §2.4 的数值。

> 图上文字用占位内容（`Reverse the word pi three times`、`cargo test --quiet`、`86.4k / 205k`），目的是展示排版节奏与数字口径，不是真实会话。

## 附录 C：设计决策记录（为什么这么选）

| 决策 | 理由 | 被否决的方案 |
|---|---|---|
| 不要气泡 | 气泡把版面切成碎片，长回答时阅读路径断裂；Zed/终端系工具都不这么做 | iMessage 式左右气泡 |
| 侧栏固定左、检查器固定右 | 与 Zed 的「左侧导航 + 右侧上下文」一致，且检查器内容天然是「当前会话的属性」 | 上下分栏、抽屉式全屏面板 |
| 强调色只给 accent 蓝 | 状态色（绿/橙/红）只用于状态，不参与装饰，避免「彩虹 UI」 | 每个 Tab 一个主题色 |
| 遥测用青绿而不是蓝色 | 与 accent 区分：蓝 = 可交互，青绿 = 只读测量值 | 全部用 accent |
| 命令面板而非更多按钮 | 35 个动作塞不下标题栏；面板把「长尾功能」收进一个可搜索入口，且不破坏 Zed 的克制 | 加一排图标按钮 / 二级菜单 |
| 对话框保留 | 破坏性操作与长表单需要明确的「确认边界」；内联编辑只用于重命名 | 全部内联 / 全部弹窗 |
| 主题走 JSON | 与 `gpui-component` 的 `ThemeConfig` 对齐，用户可替换；避免 hex 散落 | 手写 `Palette` 常量表 |
