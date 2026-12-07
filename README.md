# pi-gpui

A native desktop client for the [pi coding agent](https://github.com/badlogic/pi-mono),
built with [GPUI Kit](https://gpui-kit.com).

The app talks to `pi --mode rpc` over JSONL on stdin/stdout, so it drives the real
agent — same models, tools, extensions, sessions and cost accounting as the CLI.

## What it does

**Conversation**

- Streaming transcript with thinking blocks, tool cards (arguments, live output,
  duration, error state) and markdown rendering.
- Composer with `Enter` to send, `Ctrl+Enter` to queue (`followUp`), `!command` for a
  direct bash run and `@` for a project-file mention; inline image attachments (path
  dialog or clipboard). Slash commands live only in the composer menu; the two things
  that are not commands but belong to the window — a new session and the settings page
  — are the sidebar's `+` button and its bottom-left `Settings` row.
- Steering / follow-up mode toggles, queued-message chips, abort (also clears the queue).
- Per-turn usage: input/output/cache tokens, cost, context percent, and a token
  breakdown dialog.

**Workspaces**

- The sidebar is a workspace list, not a flat session list. A workspace is one
  directory: sessions are grouped by the `cwd` recorded in their own header, so two
  folders with the same name stay two workspaces and a session without a readable
  `cwd` lands in `Ungrouped` — nothing is guessed from titles or paths.
- The store itself is still read by the read-only indexer (`src/session_index.rs`),
  which walks `<agentDir>/sessions/*/*.jsonl` and reads only the header (`id`, `cwd`,
  `timestamp`), the last `session_info` name, the message count and the first user
  text. Files that are partial, malformed or not a session are skipped with a visible
  diagnostic, duplicates are collapsed by id keeping the newer file, and the indexer
  never writes to the store.
- The title bar carries the list's own tools: `+` adds a workspace (a directory plus an
  optional display name, with `Add and run pi here` for the restart), and the sliders
  button holds the view settings — grouping (by workspace or flat), ordering (last
  update or manual drag order) and the archive filter (unarchived by default, all,
  archived). A `Reload session store` item rescans pi's files.
- A workspace can be renamed; the alias is display-only and the grouping keeps using
  the normalised directory, so renaming never moves a session or rewrites a file.
  Workspaces can be folded, and manual order can be dragged inside one workspace.
- Each session row has a menu: rename (pi names only the session it has open, so the
  client switches first and then sends `set_session_name`), archive/unarchive, and
  copy of the session id. **pi 1.7.0 has no archive flag for sessions** — no RPC and no
  field in the store — so archiving is this client's own view state, persisted in
  `%APPDATA%\pi-gpui\settings.json`; pi's session file is never touched.
- The magnifier under the list title is a toggle: it opens the search box, clicking it
  again closes the box while keeping the query. Search matches session titles,
  workspace names and directories live, and results stay inside their workspace.
- New (optionally from an earlier transcript), clone, switch-by-path, fork-from-message,
  session renaming, HTML export, manual and automatic compaction, copy of the
  authoritative last reply.

**Working directory**

- pi is started with `Command::current_dir`; the absolute path is recorded and shown in
  the sidebar, the settings dialog and the header. `cd` opens a directory picker and
  restarts the child there.
- Opening a session shows that session's own cwd from its header — never the launch
  directory borrowed as a stand-in. When pi cannot confirm it, the row says `unknown`.

**Inspector**

- *Session*: id, model, thinking level, cwd, message/token/cost/context stats, toggles
  for auto-compaction and auto-retry, steering mode, abort, reconnect.
- *Bash*: command history with output, exit codes and per-command cancel.

**对话 / 轨迹**

Two tabs above the conversation split the one session into two readings. They are
views of the same pi session, not two data sets: 对话 draws `get_messages` (plus the
streaming events), 轨迹 draws `get_entries`/`get_tree` (plus `entry_appended`). Both
live in memory for the session on screen, so switching tabs sends nothing to pi and
never touches a running turn.

轨迹 is the session tree as a trajectory: one lane band (`Input`, `Model`, `Tool`,
`Other`) whose columns are time buckets, so a pause shows as a gap and the first and
last clock labels bound the band; the branch pi reports in `get_tree` on the left
(with entry ids); and every entry in session order on the right — `HH:MM:SS`, the
role or tool name, and the preview. `All` / `Turns` / `Tools` narrow the list, the
filter box searches time, kind, tool and text, and `Load entries` pulls new rows
incrementally. Rows are added as pi appends entries, so the view fills in during a
run, and a session opened from the sidebar or from `--session` loads its log when
`get_state` reports the new session file.

**Agent integration**

- A command menu above the composer, the way pi's TUI shows it: type `/` and keep
  typing to filter; `↑`/`↓` move the highlight (the window scrolls with it), `Enter`
  runs the highlighted row, `Esc` closes the menu, a click takes any row. The
  arrows and `Enter` are taken by an app-wide keystroke interceptor
  (`actions.rs::intercept_menu_keys`) because the editor binds those keys itself. Rows are
  pi's own commands (extensions, prompt templates, skills — `get_commands`) plus the
  TUI built-ins that act on the conversation (`/compact`, `/session`, `/resume`,
  `/name`, `/fork`, `/clone`, `/export`, `/copy`, `/stats`, `/cd`, `/sidebar`,
  `/inspector`, `/theme`, `/refresh`, `/clear`, `/stop`). A built-in runs
  a client action or an RPC command; pi's own commands are sent as `/<name>` so pi
  executes them. The list lives in `src/model/prompt.rs`. Chrome owns `/new`
  (sidebar `+`), `/settings` (sidebar bottom) and `/tree` (the *轨迹* tab);
  `/model` and `/thinking` are the two chips in the composer row (see *Model
  and thinking*), and `/login`, `/logout` and `/scoped-models` stay in pi's TUI.
  Commands the client cannot honour (`/share`, `/bug`, `/import`, `/quit`, …) are not
  offered at all.
- **Suggestions while the prompt is empty.** One row of chips above the composer
  offers only what pi actually reported: `Stop pi`/`Clear the queue` while it streams,
  `Compact context (78%)` once the context passes 60%, `Pick a model` when pi reported
  none, `Trust this project` only when a trust record says it is not trusted,
  `Turn on auto-compaction`/`Turn on auto-retry` while those switches are off,
  `Start a session` before pi wrote a session file, `Open a session (N)` from the
  read-only index, plus `Session stats` and `Open the tree`. Each chip is one RPC
  command or one existing dialog; nothing is inferred, and a missing trust record
  never becomes a "trusted" chip.
- The old hint line is gone: the prompt's own placeholder carries the grey hint and
  hides the moment you type. The launch directory moved to the status bar.
- `@` opens the file menu the same way: the project's files (hidden and build
  directories skipped) filter as you type, and `Enter` writes `@path` back into the
  prompt.
- Full extension-UI protocol: `select`, `confirm`, `input`, `editor` render as dialogs
  and reply with the chosen value; dismissing one (Escape, the close button, the
  backdrop or Cancel) sends the protocol's `cancelled` response so extensions never
  hang waiting for an answer. `notify`, `setStatus`, `setWidget`, `setTitle` and
  `set_editor_text` update the banner, status bar, composer surroundings and window
  title.
- **Model and thinking** are the two chips in the composer row, right after the
  image buttons: the model chip shows the model in use and the thinking chip its
  level; each opens its picker (`set_model` / `set_thinking_level`). `Ctrl+Shift+M`
  still cycles the model. They live here and not in the header, because that is
  where pi's TUI switches them from — next to what is about to be sent.
- Compaction events (manual or automatic) drive the inspector's compaction state and
  leave a "last compaction" note with token counts or the failure reason. Text typed
  while a compaction runs is held locally as `held` chips and replayed in order once it
  ends, because pi rejects a prompt during compaction; extension commands still run
  immediately.
- Reconnect after pi exits, with the transport failure surfaced in the banner instead
  of only on stderr.

**Settings and trust (read-only)**

The sidebar's bottom-left `Settings` row opens one dialog. *Model* comes first —
the current model and thinking level, the defaults written in `settings.json` and the
counts pi reports — with a pointer to the composer chips where they are switched.
Signing in and out and the `Ctrl+P` cycle set stay in pi's own store (`/login`,
`/logout`, `/scoped-models` in the TUI). Then two separate halves:

- *pi*: the resolved paths and raw contents of `<agentDir>/settings.json` and the
  project `.pi/settings.json` (documented keys first, unknown keys kept, values exactly
  as written), custom providers from `models.json` (endpoint, api and model ids only —
  `apiKey` is never read), the session store location, `pi --version`, and project trust
  from `<agentDir>/trust.json` together with the resources that depend on it. Global and
  project values are shown side by side, never merged into a claimed "effective" value,
  and nothing is written back.
- *GPUI*: theme, text size, panel visibility and the app's own config file. Those live in
  `%APPDATA%\pi-gpui\settings.json` (`$XDG_CONFIG_HOME/pi-gpui` elsewhere) and never
  touch pi's configuration.

Trust is reported as trusted / not trusted / unknown straight from pi's store. The client
never approves a project, never creates or edits `trust.json`, and never reads a one-shot
`--approve` flag as persistent trust. When the state is unknown or negative, the dialog
names the resources pi therefore skips.

**No extensions**

The client loads no project extensions and passes no `-e` flag: every line it shows is
either an RPC answer or a read-only read of pi's own files (`settings.json`,
`.pi/settings.json`, `models.json`, `trust.json`, the session store). Nothing is inferred
with a second implementation of pi's config merging, trust policy or session management.

`Abort retry` cancels pi's own automatic retries; there is no retry-last-turn command.

## Keyboard

| Shortcut | Action |
| --- | --- |
| `Enter` | send (or steer while streaming) |
| `Ctrl+Enter` | queue a follow-up message |
| `Esc` | stop the run and clear the queue |
| `Ctrl+N` | new session |
| `Ctrl+R` | refresh state |
| `Ctrl+B` | toggle sidebar |
| `Ctrl+J` | toggle inspector |
| `Ctrl+T` | toggle theme |
| `Ctrl+Shift+M` | cycle model |
| `Ctrl+Shift+V` | attach clipboard image |

## Running

```bash
cargo run --release
```

The binary starts `pi --mode rpc` in the current working directory. On Windows it goes
through the `pi` `.cmd` shim (`cmd /C`); on macOS and Linux it spawns the binary
directly. Requirements:

- the `pi` CLI on `PATH`, in a well-known install location, or passed explicitly
- Windows for clipboard image paste (other platforms can still attach images by path)

Platform status: Windows (x86_64-pc-windows-msvc) is the only platform this project
has been run and verified on. The macOS/Linux branches (direct spawn, `$HOME`-based
paths, no clipboard helper) compile in the source but have **not** been executed
here — no Linux/macOS host or cross toolchain is available in this environment.

### Options

```bash
pi-gpui --pi /opt/homebrew/bin/pi     # explicit CLI path
pi-gpui --approve-project             # trust project resources (.pi, .agents/skills)
pi-gpui --continue                    # continue the latest session for this directory
pi-gpui --session <path|id>           # open one session by path or id
```

`--resume` is rejected with an explanation: pi opens its interactive session picker for
it, which an RPC client cannot drive — use `--session` instead. The session flags are
kept when the app reconnects to a restarted pi.

`--pi` also accepts `--pi=<path>` and can be replaced by `PI_GPUI_PI_BIN`. The project
trust flag is **off by default** — pi's own trust policy decides — and it can also be
enabled with `PI_GPUI_APPROVE_PROJECT=1`. It only affects project resources; it is not
a tool-execution approval.

Skills are listed only from pi's `get_commands` response (`source: "skill"`, with the
exact `SKILL.md` path pi resolved), so the app shows what the agent actually loaded. The
client scans no skill directories and opens no skill files (the RPC has no body command).

`--approve-project` is a one-shot launch flag for the child process; it is not persistent
trust and the app never writes it into pi's store.

### Exporting

`Export HTML…` opens a small path dialog (default: `pi-session-<id>.html` in the
working directory), validates the folder before sending, and lets pi render and write
the file. Afterwards the inspector offers `Open` and `Locate` for the exported file.

## Layout

```
src/main.rs            bootstrap: gpui_kit::init + window
src/rpc.rs             child process, JSONL transport, request ids, base64
src/session_index.rs   read-only session-store indexer (header, title, messages, mtime)
src/model/workspaces.rs workspace grouping, search, archive filter and manual order
src/pi_files.rs        read-only pi config/trust readers + background fact scan
src/model/             protocol → render model; `prefs.rs` is this app's own settings
src/app/               view: header, sidebar, transcript, composer, inspector, dialogs
```

State lives in one `PiApp` entity; `MessageScroller` handles variable-height rows;
all colours, radii and fonts come from `cx.theme()`.

## Tests

```bash
cargo test
```

`src/model/tests.rs` covers message parsing, streaming deltas, tool execution folding,
compaction events, extension-UI cancel payloads, command metadata and the held-prompt
queue. `src/session_index.rs` covers header parsing, name/title fallbacks, truncated
lines, duplicates and the real-store smoke test; `src/model/workspaces.rs` covers
grouping by the recorded cwd, search, the archive filter, aliases and manual order.
files, ISO timestamps with offsets, duplicate collapsing, store scanning and the age
formatter. `src/pi_files.rs` covers pi's path resolution (agent dir, session dir env
override), nearest-entry trust lookup (true/false/null/invalid/missing), settings row
ordering without secrets, and graceful degradation of unreadable files. `src/model/prefs.rs`
covers the app's own settings round-trip. `src/rpc.rs` covers launch options (no implicit
`--approve`, no extension args), program resolution, missing-binary detection and base64.
