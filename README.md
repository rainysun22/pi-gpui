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

- Grouped by project across `~/.pi/agent/sessions`, so you can jump into another
  repository's session without leaving the app.
- New / clone / switch / fork-from-message, session renaming, HTML export, manual and
  automatic compaction, retry of the last turn, copy of the authoritative last reply.

**Inspector**

- *Session*: id, model, thinking level, cwd, message/token/cost/context stats, toggles
  for auto-compaction and auto-retry, steering mode, retry/abort, reconnect.
- *Tree*: session tree (model/thinking/compaction/retry entries) plus the raw session
  entry list with ids and previews.
- *Bash*: command history with output, exit codes and per-command cancel.

**Agent integration**

- Slash commands reported by pi (extensions, prompt templates, skills) in the sidebar;
  clicking one inserts it into the composer.
- Full extension-UI protocol: `select`, `confirm`, `input`, `editor` render as dialogs
  and reply with the chosen value; `notify`, `setStatus`, `setWidget`, `setTitle` and
  `set_editor_text` update the banner, status bar, composer surroundings and window
  title.
- Model picker with pricing/context metadata, thinking-level picker, model and thinking
  cycling, auto-compaction/retry switches.
- Reconnect after pi exits (header gear → *pi runtime* → Reconnect).

**Runtime info**

The gear menu shows the installed pi version, defaults, install/settings paths, npm
packages, providers (auth kind + model count, never the secret), configured MCP servers,
and a skills browser: pick a skill to read its `SKILL.md` in a dialog. Reconnect and
light/dark theme live here too.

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

The binary starts `pi` in the current working directory. Requirements:

- the `pi` CLI on `PATH` (or reachable through `cmd /C pi`)
- Windows for clipboard image paste (other platforms can still attach images by path)

## Layout

```
src/main.rs    bootstrap: gpui_kit::init + window
src/rpc.rs     child process, JSONL transport, request ids, base64
src/model.rs   protocol → render model (messages, blocks, tools, stats, sessions)
src/app.rs     view: header, sidebar, transcript, composer, inspector, dialogs, actions
```

State lives in one `PiApp` entity; `MessageScroller` handles variable-height rows;
all colours, radii and fonts come from `cx.theme()`.

## Tests

```bash
cargo test
```

`src/model.rs` covers message parsing, streaming deltas, tool execution folding, session
title extraction, directory encoding, stats and formatting.
