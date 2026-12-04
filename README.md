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
  direct bash run, inline image attachments (path dialog or clipboard).
- Steering / follow-up mode toggles, queued-message chips, abort (also clears the queue).
- Per-turn usage: input/output/cache tokens, cost, context percent, and a token
  breakdown dialog.

**Sessions**

- New (optionally from an earlier transcript), clone, switch-by-path, fork-from-message,
  session renaming, HTML export, manual and automatic compaction, copy of the
  authoritative last reply.

**Inspector**

- *Session*: id, model, thinking level, cwd, message/token/cost/context stats, toggles
  for auto-compaction and auto-retry, steering mode, abort, reconnect.
- *Tree*: session tree (model/thinking/compaction/retry entries) plus the raw session
  entry list with ids and previews.
- *Bash*: command history with output, exit codes and per-command cancel.

**Agent integration**

- Slash commands reported by pi (extensions, prompt templates, skills) in the sidebar;
  clicking one inserts it into the composer.
- Full extension-UI protocol: `select`, `confirm`, `input`, `editor` render as dialogs
  and reply with the chosen value; dismissing one (Escape, the close button, the
  backdrop or Cancel) sends the protocol's `cancelled` response so extensions never
  hang waiting for an answer. `notify`, `setStatus`, `setWidget`, `setTitle` and
  `set_editor_text` update the banner, status bar, composer surroundings and window
  title.
- Model picker with pricing/context metadata, thinking-level picker, model and thinking
  cycling, auto-compaction/retry switches.
- Compaction events (manual or automatic) drive the inspector's compaction state and
  leave a "last compaction" note with token counts or the failure reason.
- Reconnect after pi exits, with the transport failure surfaced in the banner instead
  of only on stderr.

**Runtime info**

The gear menu shows only what the RPC reports: the active model, thinking level,
steering/follow-up modes, context usage, session id and file, message count, connection
state, the number of available models and commands, and a skills browser fed by
`get_commands` (name, scope and the resolved path; the body is not part of the protocol,
so there is no viewer). Pi's install version, packages and MCP servers are **not** shown:
the protocol does not expose them, and the client does not read pi's files to invent
them. Reconnect and light/dark theme live here too.

Session listing is not part of the RPC either, so the sidebar shows the current session
file and `Switch session…` opens one by path instead of scanning `~/.pi/agent/sessions`.
Likewise there is no retry-last-turn command: `Abort retry` cancels pi's own automatic
retries.

## Keyboard

| Shortcut | Action |
| --- | --- |
| `Enter` | send (or steer while streaming) |
| `Ctrl+Enter` | queue a follow-up message |
| `Esc` | stop the run and clear the queue |
| `Ctrl+N` | new session |
| `Ctrl+R` | refresh state |
| `Ctrl+B` | toggle command sidebar |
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
client scans no skill directories, opens no skill files (the RPC has no body command),
reads no `settings.json`/`auth.json`/`models-store.json`/`mcp.json`, and keeps no second
copy of pi's configuration.

### Exporting

`Export HTML…` opens a small path dialog (default: `pi-session-<id>.html` in the
working directory), validates the folder before sending, and lets pi render and write
the file. Afterwards the inspector offers `Open` and `Locate` for the exported file.

## Layout

```
src/main.rs    bootstrap: gpui_kit::init + window
src/rpc.rs     child process, JSONL transport, request ids, base64
src/model/     protocol → render model (messages, blocks, tools, stats, commands, skills)
src/app/       view: header, sidebar, transcript, composer, inspector, dialogs, actions
```

State lives in one `PiApp` entity; `MessageScroller` handles variable-height rows;
all colours, radii and fonts come from `cx.theme()`.

## Tests

```bash
cargo test
```

`src/model.rs` covers message parsing, streaming deltas, tool execution folding, session
title extraction, directory encoding, stats and formatting, compaction event mapping
(manual vs automatic), extension-UI cancel payloads and skill discovery.
`src/rpc.rs` covers launch options (no implicit `--approve`), program resolution,
missing-binary detection and base64.
