//! The pi desktop workspace.
//!
//! A header (session + model controls), a left rail of slash commands, the
//! transcript with its composer, and an inspector for session stats, the
//! session tree and bash output.

use futures::StreamExt;
use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::Selectable as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    message_scroller::{MessageScroller, MessageScrollerState},
    progress::Progress,
    switch::Switch,
    text::TextView,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::PathBuf;

use crate::model::{
    self, BashRecord, Block, CmdInfo, Conversation, EntryInfo, ForkPoint, Msg, Role, Stats, Status,
    ToolStatus, format_cost, format_tokens,
};
use crate::rpc::{self, ClientEvent, ClientGlobal, PiClient};

actions!(
    pi,
    [
        AbortRun,
        NewSessionShortcut,
        RefreshShortcut,
        ToggleSidebarShortcut,
        ToggleInspectorShortcut,
        ToggleThemeShortcut,
        CycleModelShortcut,
        PasteImageShortcut
    ]
);

#[derive(Clone, Copy, PartialEq)]
enum InspectorTab {
    Session,
    Tree,
    Bash,
}

#[derive(Clone, Copy)]
enum Submit {
    Send,
    FollowUp,
}

#[derive(Clone, Copy)]
enum UiAction {
    Refresh,
    NewSession,
    Stop,
    ClearQueue,
    PickModel,
    PickThinking,
    Settings,
    Compact,
    Bash,
    AttachImage,
    Rename,
    SwitchSession,
    Fork,
    Clone,
    ExportHtml,
    AbortRetry,
    ToggleTheme,
    ToggleSidebar,
    ToggleInspector,
    TabSession,
    TabTree,
    TabBash,
    AbortBash,
    Reconnect,
    Stats,
    Retry,
    About,
    CycleModel,
    CycleThinking,
    CopyLastReply,
    LoadEntries,
}

pub struct PiApp {
    client: PiClient,
    conv: Conversation,
    status: Status,
    stats: Stats,
    models: Vec<model::ModelInfo>,
    thinking_levels: Vec<String>,
    commands: Vec<CmdInfo>,
    tree: Vec<EntryInfo>,
    entries: Vec<EntryRow>,
    fork_points: Vec<ForkPoint>,
    bash_log: Vec<BashRecord>,
    steering: Vec<String>,
    follow_up: Vec<String>,
    pending_images: Vec<(String, String, String)>, // path, mime, base64
    cwd: String,
    banner: Option<String>,
    banner_kind: BannerKind,
    activity: String,
    show_sidebar: bool,
    show_inspector: bool,
    inspector_tab: InspectorTab,
    composer: Entity<TextareaState>,
    scroller: Entity<MessageScrollerState>,
    name_input: Entity<InputState>,
    path_input: Entity<InputState>,
    bash_input: Entity<TextareaState>,
    compact_input: Entity<TextareaState>,
    ext_input: Entity<TextareaState>,
    sessions: Vec<model::SessionRef>,
    projects: Vec<model::ProjectSessions>,
    status_entries: Vec<(String, String)>,
    widgets: Vec<(String, String, Vec<String>)>,
    disconnected: bool,
    last_rows: usize,
    /// Last compaction outcome, shown in the session inspector.
    compaction_note: Option<String>,
    /// Last line that failed to parse, so repeated noise only warns once.
    last_bad_line: Option<String>,
    me: WeakEntity<PiApp>,
}

/// One session-log entry, as returned by the `get_entries` RPC command.
pub struct EntryRow {
    pub id: String,
    pub kind: String,
    pub preview: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BannerKind {
    Info,
    Warning,
    Error,
}

// ------------------------------------------------------------ extension ui

/// Tell pi an extension dialog was dismissed. Without this the extension keeps
/// waiting for an answer that never comes (pi's select/input/editor resolve to
/// `undefined`, confirm resolves to `false`).
fn cancel_extension_ui(cx: &mut App, request_id: &str) {
    rpc::client(cx).send(model::extension_cancel_payload(request_id));
}

impl PiApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| ".".to_string());
        let (client, events, launch_error) = match PiClient::spawn(cwd.clone()) {
            Ok((client, events)) => (client, Some(events), None),
            Err(error) => (
                PiClient::offline(cwd.clone()),
                None,
                Some(format!(
                    "Could not start pi ({}): {error}. Install the pi CLI or pass --pi <path>.",
                    PiClient::offline(cwd.clone()).program()
                )),
            ),
        };
        cx.set_global(ClientGlobal(client.clone()));
        cx.bind_keys([
            KeyBinding::new("escape", AbortRun, None),
            KeyBinding::new("ctrl-n", NewSessionShortcut, None),
            KeyBinding::new("ctrl-r", RefreshShortcut, None),
            KeyBinding::new("ctrl-b", ToggleSidebarShortcut, None),
            KeyBinding::new("ctrl-j", ToggleInspectorShortcut, None),
            KeyBinding::new("ctrl-t", ToggleThemeShortcut, None),
            KeyBinding::new("ctrl-shift-m", CycleModelShortcut, None),
            KeyBinding::new("ctrl-shift-v", PasteImageShortcut, None),
        ]);

        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Ask pi to do something…")
                .submit_on_enter(true)
        });
        composer.update(cx, |state, cx| state.set_submit_on_enter(true, cx));
        let scroller = cx.new(|cx| MessageScrollerState::new(1, cx));
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Session name"));
        let path_input = cx.new(|cx| InputState::new(window, cx).placeholder("Path"));
        let bash_input = cx.new(|cx| TextareaState::new(window, cx).placeholder("shell command…"));
        let compact_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Extra instructions for the summary (optional)")
        });

        let ext_input = cx.new(|cx| TextareaState::new(window, cx).submit_on_enter(true));

        let mut app = Self {
            client,
            conv: Conversation::default(),
            status: Status::default(),
            stats: Stats::default(),
            models: Vec::new(),
            thinking_levels: Vec::new(),
            commands: Vec::new(),
            tree: Vec::new(),
            entries: Vec::new(),
            fork_points: Vec::new(),
            bash_log: Vec::new(),
            steering: Vec::new(),
            follow_up: Vec::new(),
            pending_images: Vec::new(),
            cwd,
            banner: launch_error.clone(),
            banner_kind: if launch_error.is_some() {
                BannerKind::Error
            } else {
                BannerKind::Info
            },
            activity: String::new(),
            show_sidebar: true,
            show_inspector: true,
            inspector_tab: InspectorTab::Session,
            composer,
            scroller,
            name_input,
            path_input,
            bash_input,
            compact_input,
            ext_input,
            sessions: Vec::new(),
            projects: Vec::new(),
            status_entries: Vec::new(),
            widgets: Vec::new(),
            disconnected: launch_error.is_some(),
            last_rows: 1,
            compaction_note: None,
            last_bad_line: None,
            me: cx.entity().downgrade(),
        };

        cx.subscribe_in(
            &app.composer,
            window,
            |this, _editor, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { secondary, .. } = event {
                    let submit = if *secondary {
                        Submit::FollowUp
                    } else {
                        Submit::Send
                    };
                    this.submit(submit, window, cx);
                }
            },
        )
        .detach();

        cx.subscribe_in(
            &app.bash_input,
            window,
            |this, _input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let command = this.bash_input.read(cx).value().trim().to_string();
                    if !command.is_empty() {
                        this.run_bash(command, false, cx);
                        this.bash_input
                            .update(cx, |state, cx| state.set_value("", window, cx));
                    }
                }
            },
        )
        .detach();

        cx.subscribe_in(
            &app.name_input,
            window,
            |this, _input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let name = this.name_input.read(cx).value().trim().to_string();
                    if !name.is_empty() {
                        rpc::client(cx).request("set_session_name", json!({ "name": name }));
                        window.close_dialog(cx);
                    }
                }
            },
        )
        .detach();

        if let Some(events) = events {
            app.attach_events(events, window, cx);
        }

        let composer = app.composer.clone();
        composer.update(cx, |state, cx| state.focus(window, cx));
        app.refresh(cx);
        match launch_error {
            Some(error) => app.fail_banner(error),
            None => app.banner = None,
        }
        app
    }

    // ------------------------------------------------------------ transport

    /// Pump a client's event stream into this view until it closes.
    fn attach_events(
        &mut self,
        mut events: futures::channel::mpsc::UnboundedReceiver<ClientEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.next().await {
                let _ = this.update_in(cx, |app, window, cx| app.handle_event(event, window, cx));
            }
        })
        .detach();
    }

    fn reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.client.launch().clone().with_cwd(self.cwd.clone());
        match PiClient::spawn_with(options) {
            Ok((client, events)) => {
                self.client = client.clone();
                cx.set_global(ClientGlobal(client));
                self.disconnected = false;
                self.banner = None;
                self.attach_events(events, window, cx);
                self.say("Reconnected to pi");
                self.refresh(cx);
            }
            Err(error) => {
                self.fail_banner(format!(
                    "Could not start pi ({}): {error}",
                    self.client.program()
                ));
            }
        }
        cx.notify();
    }

    /// Escape: stop the run (and drop anything queued), or clear the banner.
    fn interrupt(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.status.streaming {
            let client = rpc::client(cx);
            client.request("clear_queue", json!({}));
            client.request("abort", json!({}));
            self.say("Stopping");
        } else if self.banner.is_some() {
            self.banner = None;
        }
        cx.notify();
    }

    /// Attach the clipboard image (Windows) as a pending attachment.
    fn paste_image(&mut self, cx: &mut Context<Self>) {
        match read_clipboard_png() {
            Some(bytes) if !bytes.is_empty() => {
                self.pending_images.push((
                    "clipboard.png".to_string(),
                    "image/png".to_string(),
                    rpc::base64(&bytes),
                ));
                self.say("Image attached from clipboard");
            }
            _ => self.warn_banner("No image found on the clipboard"),
        }
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let client = rpc::client(cx);
        client.request("get_state", json!({}));
        client.request("get_messages", json!({}));
        client.request("get_session_stats", json!({}));
        client.request("get_available_models", json!({}));
        client.request("get_commands", json!({}));
        client.request("get_available_thinking_levels", json!({}));
        client.request("get_tree", json!({}));
        self.refresh_sessions(cx);
    }

    fn handle_event(&mut self, event: ClientEvent, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        match event {
            ClientEvent::Line(line) => {
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    self.protocol_warning(&line, cx);
                    return;
                };
                match model::s(&value, "type").as_str() {
                    "response" => self.handle_response(&value, cx),
                    "agent_start" => {
                        self.status.streaming = true;
                        self.banner = None;
                        self.activity = "Thinking".into();
                    }
                    "agent_settled" => {
                        self.status.streaming = false;
                        self.activity.clear();
                        self.refresh(cx);
                    }
                    "queue_update" => {
                        self.steering = string_list(&value, "steering");
                        self.follow_up = string_list(&value, "followUp");
                        self.status.pending = (self.steering.len() + self.follow_up.len()) as u64;
                    }
                    "session_info_changed" => {
                        self.status.session_name = model::s(&value, "name");
                    }
                    "thinking_level_changed" => {
                        self.status.thinking_level = model::s(&value, "level");
                    }
                    // pi reports `compaction_start`/`compaction_end` with a
                    // `manual|threshold|overflow` reason; `auto_compaction_*` is
                    // the same lifecycle when a build spells it that way.
                    "compaction_start"
                    | "compaction_end"
                    | "auto_compaction_start"
                    | "auto_compaction_end" => self.handle_compaction(&value, cx),
                    "auto_retry_start" => {
                        self.activity = format!(
                            "Retrying {}/{} in {}s",
                            model::u(&value, "attempt"),
                            model::u(&value, "maxAttempts"),
                            model::u(&value, "delayMs") / 1000
                        );
                    }
                    "auto_retry_end" => {
                        self.activity.clear();
                        if !model::b(&value, "success") {
                            self.banner = model::os(&value, "finalError")
                                .map(|error| format!("Retry failed: {error}"));
                        }
                    }
                    "summarization_retry_scheduled" => {
                        self.activity = format!(
                            "Summarization retry {}/{}",
                            model::u(&value, "attempt"),
                            model::u(&value, "maxAttempts")
                        );
                    }
                    "summarization_retry_finished" => self.activity.clear(),
                    "extension_error" => {
                        self.fail_banner(format!(
                            "Extension error ({}): {}",
                            model::s(&value, "extensionPath"),
                            model::s(&value, "error")
                        ));
                    }
                    "extension_ui_request" => self.handle_extension_ui(&value, window, cx),
                    "bash_execution_update" => {
                        let id = model::s(&value, "id");
                        let delta = model::s(&value, "delta");
                        if let Some(record) = self.bash_log.iter_mut().find(|r| r.id == id) {
                            record.output.push_str(&delta);
                        }
                    }
                    "error" => self.banner = Some(model::s(&value, "message")),
                    "message_start"
                    | "message_update"
                    | "message_end"
                    | "turn_start"
                    | "turn_end"
                    | "agent_end"
                    | "entry_appended"
                    | "tool_execution_start"
                    | "tool_execution_update"
                    | "tool_execution_end" => {
                        self.conv.apply(&value);
                    }
                    _ => {}
                }
                self.sync_scroller(cx);
                cx.notify();
            }
            ClientEvent::Stderr(line) => {
                let lower = line.to_lowercase();
                if lower.contains("error") || lower.contains("warn") {
                    self.warn_banner(line);
                }
            }
            ClientEvent::Exited(code) => {
                self.disconnected = true;
                self.status.streaming = false;
                self.activity.clear();
                let never_connected = self.status.session_id.is_empty();
                let program = self.client.program();
                self.fail_banner(match (code, never_connected) {
                    (Some(code), true) => format!(
                        "pi exited with code {code} before connecting — check the pi CLI path ({program}) or start with --pi <path>"
                    ),
                    (Some(code), false) => {
                        format!("pi exited with code {code} — press Reconnect to restart it")
                    }
                    (None, true) => format!(
                        "pi exited before connecting — check the pi CLI path ({program}) or start with --pi <path>"
                    ),
                    (None, false) => "pi exited — press Reconnect to restart it".to_string(),
                });
                cx.notify();
            }
            // The transport itself failed (pipe closed, write refused, process
            // untrackable). Make it visible instead of dying in the console.
            ClientEvent::TransportError(message) => {
                self.disconnected = !self.client.is_alive();
                self.status.streaming = false;
                self.activity.clear();
                self.fail_banner(message);
                cx.notify();
            }
        }
    }

    /// An unparsable line is worth one warning, not one per frame.
    fn protocol_warning(&mut self, line: &str, cx: &mut Context<Self>) {
        let preview = truncate(line.trim(), 120);
        if self.last_bad_line.as_deref() == Some(preview.as_str()) {
            return;
        }
        self.last_bad_line = Some(preview.clone());
        self.warn_banner(format!("pi sent a line that is not JSON: {preview}"));
        cx.notify();
    }

    /// Drive the compaction indicator from either event spelling.
    fn handle_compaction(&mut self, value: &Value, cx: &mut Context<Self>) {
        let Some(event) = model::parse_compaction(value) else {
            return;
        };
        match event.phase {
            model::CompactionPhase::Start => {
                self.status.compacting = true;
                self.status.auto_compacting = event.is_auto();
                self.activity = if event.is_auto() {
                    format!("Auto-compacting ({})…", event.reason)
                } else {
                    "Compacting…".to_string()
                };
            }
            model::CompactionPhase::End => {
                self.status.compacting = false;
                self.status.auto_compacting = false;
                self.activity.clear();
                if event.aborted {
                    self.compaction_note = Some(format!("{} aborted", event.label()));
                    self.warn_banner(format!("{} aborted", event.label()));
                } else if let Some(error) = &event.error {
                    // pi's errorMessage usually already starts with "Compaction failed:".
                    let reason = error
                        .trim()
                        .trim_start_matches("Compaction failed:")
                        .trim()
                        .to_string();
                    let reason = if reason.is_empty() {
                        error.trim().to_string()
                    } else {
                        reason
                    };
                    self.compaction_note = Some(format!("{} failed: {reason}", event.label()));
                    self.fail_banner(format!("{} failed: {reason}", event.label()));
                } else {
                    self.compaction_note = Some(format!(
                        "{} · {} → {} tokens",
                        event.label(),
                        format_tokens(event.tokens_before),
                        format_tokens(event.tokens_after)
                    ));
                    self.refresh(cx);
                }
            }
        }
        cx.notify();
    }

    fn sync_scroller(&mut self, cx: &mut Context<Self>) {
        let count = self.conv.rows().max(1);
        if count != self.last_rows {
            self.last_rows = count;
            let scroller = self.scroller.clone();
            scroller.update(cx, |state, cx| {
                state.reset(count, cx);
                state.scroll_to_end(cx);
            });
        }
    }

    fn handle_response(&mut self, value: &Value, cx: &mut Context<Self>) {
        let command = model::s(value, "command");
        if !model::b(value, "success") {
            let error = model::s(value, "error");
            self.fail_banner(if error.is_empty() {
                format!("`{command}` failed")
            } else {
                error
            });
            cx.notify();
            return;
        }
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        match command.as_str() {
            "get_state" => {
                self.status.apply(&data);
                if self
                    .status
                    .model
                    .as_ref()
                    .map(|m| m.reasoning)
                    .unwrap_or(false)
                    && self.thinking_levels.is_empty()
                {
                    rpc::client(cx).request("get_available_thinking_levels", json!({}));
                }
            }
            "get_messages" => {
                if let Some(messages) = data.get("messages").and_then(|m| m.as_array()) {
                    self.conv.load(messages);
                    self.sync_scroller(cx);
                    let scroller = self.scroller.clone();
                    scroller.update(cx, |state, cx| state.scroll_to_end(cx));
                }
            }
            "get_session_stats" => self.stats = Stats::from_value(&data),
            "get_available_models" => {
                if let Some(models) = data.get("models").and_then(|m| m.as_array()) {
                    self.models = models.iter().map(model::ModelInfo::from_value).collect();
                }
            }
            "get_commands" => {
                if let Some(commands) = data.get("commands").and_then(|m| m.as_array()) {
                    self.commands = commands.iter().map(CmdInfo::from_value).collect();
                }
            }
            "get_available_thinking_levels" => {
                if let Some(levels) = data.get("levels").and_then(|m| m.as_array()) {
                    self.thinking_levels = levels
                        .iter()
                        .filter_map(|l| l.as_str().map(|s| s.to_string()))
                        .collect();
                }
            }
            "set_model" => {
                let info = model::ModelInfo::from_value(&data);
                self.status.model = Some(info);
                self.refresh(cx);
            }
            "cycle_model" => {
                if let Some(info) = data.get("model") {
                    self.status.model = Some(model::ModelInfo::from_value(info));
                }
                if let Some(level) = data.get("thinkingLevel").and_then(|l| l.as_str()) {
                    self.status.thinking_level = level.to_string();
                }
            }
            "cycle_thinking_level" => {
                if let Some(level) = data.get("level").and_then(|l| l.as_str()) {
                    self.status.thinking_level = level.to_string();
                }
            }
            "set_thinking_level" => {
                if let Some(level) = data.get("level").and_then(|l| l.as_str()) {
                    self.status.thinking_level = level.to_string();
                }
            }
            "clear_queue" => {
                self.steering.clear();
                self.follow_up.clear();
                self.status.pending = 0;
            }
            "get_tree" => {
                if let Some(tree) = data.get("tree").and_then(|t| t.as_array()) {
                    let mut entries = Vec::new();
                    flatten_tree(tree, 0, &mut entries);
                    self.tree = entries;
                }
            }
            "get_fork_messages" => {
                if let Some(messages) = data.get("messages").and_then(|m| m.as_array()) {
                    self.fork_points = messages
                        .iter()
                        .map(|m| ForkPoint {
                            entry_id: model::s(m, "entryId"),
                            text: model::s(m, "text"),
                        })
                        .collect();
                }
            }
            "new_session" | "switch_session" | "fork" | "clone" => {
                if !model::b(&data, "cancelled") {
                    self.conv.clear();
                    // The compaction note belongs to the session we just left.
                    self.compaction_note = None;
                    self.sync_scroller(cx);
                    self.refresh(cx);
                    self.activity.clear();
                    self.say("Session switched");
                }
            }
            "set_session_name" => self.status.session_name = model::s(&data, "name"),
            "bash" => {
                let id = model::s(value, "id");
                if let Some(record) = self.bash_log.iter_mut().find(|r| r.id == id) {
                    record.running = false;
                    record.exit_code = data.get("exitCode").and_then(|c| c.as_i64());
                    let output = model::s(&data, "output");
                    if !output.is_empty() {
                        record.output = output;
                    }
                }
            }
            "export_html" => {
                self.say(format!("Exported to {}", model::s(&data, "path")));
            }
            "abort_bash" => {}
            "get_last_assistant_text" => {
                let text = model::s(&data, "text");
                if text.is_empty() {
                    self.say("No assistant reply yet");
                } else {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.say("Copied last reply");
                }
            }
            "get_entries" => {
                if let Some(entries) = data.get("entries").and_then(|e| e.as_array()) {
                    self.entries = entries.iter().map(entry_row).collect();
                }
            }
            "compact" => {
                self.activity.clear();
                self.refresh(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn handle_extension_ui(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let method = model::s(value, "method");
        let id = model::s(value, "id");
        match method.as_str() {
            "notify" => {
                let prefix = match model::s(value, "notifyType").as_str() {
                    "warning" => "Warning: ",
                    "error" => "Error: ",
                    _ => "",
                };
                let message = format!("{prefix}{}", model::s(value, "message"));
                if prefix.is_empty() {
                    self.say(message);
                } else {
                    self.warn_banner(message);
                }
            }
            "setStatus" => {
                let key = model::s(value, "statusKey");
                let text = model::s(value, "statusText");
                if text.is_empty() {
                    self.status_entries.retain(|(k, _)| k != &key);
                } else if let Some(entry) = self.status_entries.iter_mut().find(|(k, _)| k == &key)
                {
                    entry.1 = text;
                } else {
                    self.status_entries.push((key, text));
                }
            }
            "setWidget" => {
                let key = model::s(value, "widgetKey");
                let placement = model::s(value, "widgetPlacement");
                let lines: Vec<String> = value
                    .get("widgetLines")
                    .and_then(|l| l.as_array())
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|line| line.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                self.widgets.retain(|(k, _, _)| k != &key);
                if !lines.is_empty() {
                    self.widgets.push((
                        key,
                        if placement.is_empty() {
                            "aboveEditor".to_string()
                        } else {
                            placement
                        },
                        lines,
                    ));
                }
            }
            "setTitle" => {
                let title = model::s(value, "title");
                if !title.is_empty() {
                    window.set_window_title(&title);
                }
            }
            "set_editor_text" => {
                let text = model::s(value, "text");
                self.composer
                    .update(cx, |state, cx| state.set_value(text, window, cx));
            }
            "select" => {
                let options: Vec<String> = value
                    .get("options")
                    .and_then(|o| o.as_array())
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                item.as_str().map(|s| s.to_string()).or_else(|| {
                                    item.get("value")
                                        .and_then(|v| v.as_str())
                                        .map(|s| s.to_string())
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let title = model::s(value, "title");
                let request_id = id.clone();
                window.open_dialog(cx, move |dialog, _window, _cx| {
                    let rows: Vec<Button> = options
                        .iter()
                        .map(|option| {
                            let chosen = option.clone();
                            let request_id = request_id.clone();
                            Button::new(format!("ext-select-{}-{}", request_id, option))
                                .ghost()
                                .small()
                                .w_full()
                                .label(option.clone())
                                .on_click(move |_, window, cx| {
                                    rpc::client(cx).send(json!({
                                        "type": "extension_ui_response",
                                        "id": request_id,
                                        "value": chosen,
                                    }));
                                    window.close_dialog(cx);
                                })
                        })
                        .collect();
                    dialog
                        .title(title.clone())
                        .w(px(480.))
                        .on_cancel({
                            let request_id = request_id.clone();
                            move |_, _, cx| {
                                cancel_extension_ui(cx, &request_id);
                                true
                            }
                        })
                        .child(
                            div()
                                .id("ext-select-rows")
                                .max_h(px(400.))
                                .overflow_y_scroll()
                                .child(v_flex().gap_1().children(rows)),
                        )
                });
            }
            "confirm" => {
                let title = model::s(value, "title");
                let message = model::s(value, "message");
                let request_id = id.clone();
                window.open_dialog(cx, move |dialog, _window, _cx| {
                    let request_id = request_id.clone();
                    dialog
                        .title(title.clone())
                        .w(px(460.))
                        .on_cancel({
                            let request_id = request_id.clone();
                            move |_, _, cx| {
                                cancel_extension_ui(cx, &request_id);
                                true
                            }
                        })
                        .child(div().text_sm().child(message.clone()))
                        .footer(
                            DialogFooter::new()
                                .gap_2()
                                .child(DialogClose::new().child(
                                    Button::new("ext-confirm-cancel").outline().label("Cancel"),
                                ))
                                .child(
                                    DialogAction::new().child(
                                        Button::new("ext-confirm-ok")
                                            .primary()
                                            .label("Confirm")
                                            .on_click(move |_, window, cx| {
                                                rpc::client(cx).send(json!({
                                                    "type": "extension_ui_response",
                                                    "id": request_id,
                                                    "confirmed": true,
                                                }));
                                                window.close_dialog(cx);
                                            }),
                                    ),
                                ),
                        )
                });
            }
            "input" | "editor" => {
                let title = model::s(value, "title");
                let placeholder = model::s(value, "placeholder");
                let prefill = model::s(value, "prefill");
                let is_editor = method == "editor";
                let rows = if is_editor { 10. } else { 2. };
                let input = self.ext_input.clone();
                input.update(cx, |state, cx| state.set_value(prefill, window, cx));
                let request_id = id.clone();
                let first_focus = Cell::new(true);
                window.open_dialog(cx, move |dialog, window, cx| {
                    let field = input.clone();
                    let submit = input.clone();
                    let request_id = request_id.clone();
                    if first_focus.replace(false) {
                        field.update(cx, |state, cx| state.focus(window, cx));
                    }
                    dialog
                        .title(title.clone())
                        .w(px(if is_editor { 620. } else { 480. }))
                        .on_cancel({
                            let request_id = request_id.clone();
                            move |_, _, cx| {
                                cancel_extension_ui(cx, &request_id);
                                true
                            }
                        })
                        .when(!placeholder.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(placeholder.clone()),
                            )
                        })
                        .child(Textarea::new(&field).h(px(28. * rows)))
                        .footer(
                            DialogFooter::new()
                                .gap_2()
                                .child(DialogClose::new().child(
                                    Button::new("ext-input-cancel").outline().label("Cancel"),
                                ))
                                .child(
                                    DialogAction::new().child(
                                        Button::new("ext-input-ok")
                                            .primary()
                                            .label("Submit")
                                            .on_click(move |_, window, cx| {
                                                let value =
                                                    submit.read(cx).value().trim().to_string();
                                                rpc::client(cx).send(json!({
                                                    "type": "extension_ui_response",
                                                    "id": request_id,
                                                    "value": value,
                                                }));
                                                window.close_dialog(cx);
                                            }),
                                    ),
                                ),
                        )
                });
            }
            _ => {}
        }
        self.sync_scroller(cx);
        cx.notify();
    }

    // ------------------------------------------------------------ actions

    fn action(&mut self, action: UiAction, window: &mut Window, cx: &mut Context<Self>) {
        let needs_pi = matches!(
            action,
            UiAction::NewSession
                | UiAction::Stop
                | UiAction::ClearQueue
                | UiAction::AbortRetry
                | UiAction::AbortBash
                | UiAction::CycleModel
                | UiAction::CycleThinking
                | UiAction::CopyLastReply
                | UiAction::LoadEntries
                | UiAction::Retry
                | UiAction::Refresh
                | UiAction::ExportHtml
                | UiAction::Clone
        );
        if needs_pi && !self.require_connection(cx) {
            return;
        }
        let client = rpc::client(cx);
        match action {
            UiAction::Refresh => self.refresh(cx),
            UiAction::NewSession => {
                client.request("new_session", json!({}));
            }
            UiAction::Stop => {
                client.request("abort", json!({}));
            }
            UiAction::Reconnect => self.reconnect(window, cx),
            UiAction::Stats => self.open_stats_dialog(window, cx),
            UiAction::About => self.open_about_dialog(window, cx),
            UiAction::Retry => self.retry_last(window, cx),
            UiAction::ClearQueue => {
                client.request("clear_queue", json!({}));
            }
            UiAction::AbortRetry => {
                client.request("abort_retry", json!({}));
            }
            UiAction::AbortBash => {
                client.request("abort_bash", json!({}));
                self.say("Cancelling running bash command…");
            }
            UiAction::CycleModel => {
                client.request("cycle_model", json!({}));
                self.say("Cycling model…");
            }
            UiAction::CycleThinking => {
                client.request("cycle_thinking_level", json!({}));
            }
            UiAction::CopyLastReply => {
                client.request("get_last_assistant_text", json!({}));
            }
            UiAction::LoadEntries => {
                client.request("get_entries", json!({}));
                self.say("Loading session entries…");
            }
            UiAction::PickModel => self.open_model_dialog(window, cx),
            UiAction::PickThinking => self.open_thinking_dialog(window, cx),
            UiAction::Settings => {
                self.inspector_tab = InspectorTab::Session;
                self.show_inspector = true;
            }
            UiAction::Compact => self.open_compact_dialog(window, cx),
            UiAction::Bash => self.open_bash_dialog(window, cx),
            UiAction::AttachImage => self.open_attach_dialog(window, cx),
            UiAction::Rename => self.open_rename_dialog(window, cx),
            UiAction::SwitchSession => self.open_switch_dialog(window, cx),
            UiAction::Fork => {
                client.request("get_fork_messages", json!({}));
                self.open_fork_dialog(window, cx);
            }
            UiAction::Clone => {
                client.request("clone", json!({}));
            }
            UiAction::ExportHtml => {
                client.request("export_html", json!({}));
            }
            UiAction::ToggleTheme => {
                let dark = cx.theme().mode.is_dark();
                Theme::change(
                    if dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    },
                    Some(window),
                    cx,
                );
            }
            UiAction::ToggleSidebar => self.show_sidebar = !self.show_sidebar,
            UiAction::ToggleInspector => self.show_inspector = !self.show_inspector,
            UiAction::TabSession => self.inspector_tab = InspectorTab::Session,
            UiAction::TabTree => self.inspector_tab = InspectorTab::Tree,
            UiAction::TabBash => self.inspector_tab = InspectorTab::Bash,
        }
        cx.notify();
    }

    fn submit(&mut self, submit: Submit, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if !self.require_connection(cx) {
            return;
        }
        if let Some(command) = text.strip_prefix('!') {
            let command = command.trim().to_string();
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
            if !command.is_empty() {
                self.run_bash(command, false, cx);
            }
            return;
        }

        let mut params = json!({ "message": text });
        if !self.pending_images.is_empty() {
            let images: Vec<Value> = self
                .pending_images
                .iter()
                .map(|(_, mime, data)| json!({ "type": "image", "mimeType": mime, "data": data }))
                .collect();
            params["images"] = json!(images);
        }
        if self.status.streaming {
            params["streamingBehavior"] = match submit {
                Submit::Send => json!("steer"),
                Submit::FollowUp => json!("followUp"),
            };
        }
        rpc::client(cx).request("prompt", params);
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.pending_images.clear();
        self.status.streaming = true;
        self.activity = "Thinking".into();
        self.banner = None;
        cx.notify();
    }

    /// Gate a command on a live pi process so the window says what is wrong
    /// instead of silently dropping the request.
    fn require_connection(&mut self, cx: &mut Context<Self>) -> bool {
        if self.client.is_alive() {
            self.disconnected = false;
            return true;
        }
        self.disconnected = true;
        self.fail_banner(format!(
            "pi is not running ({}). Press Reconnect, or pass --pi <path> if it lives elsewhere.",
            self.client.program()
        ));
        cx.notify();
        false
    }

    fn run_bash(&mut self, command: String, exclude: bool, cx: &mut Context<Self>) {
        if !self.require_connection(cx) {
            return;
        }
        let id = rpc::client(cx).request(
            "bash",
            json!({ "command": command, "excludeFromContext": exclude }),
        );
        self.bash_log.push(BashRecord {
            id,
            command,
            output: String::new(),
            exit_code: None,
            running: true,
        });
        self.inspector_tab = InspectorTab::Bash;
        self.show_inspector = true;
        cx.notify();
    }

    fn say(&mut self, message: impl Into<String>) {
        self.banner = Some(message.into());
        self.banner_kind = BannerKind::Info;
    }

    fn warn_banner(&mut self, message: impl Into<String>) {
        self.banner = Some(message.into());
        self.banner_kind = BannerKind::Warning;
    }

    fn fail_banner(&mut self, message: impl Into<String>) {
        self.banner = Some(message.into());
        self.banner_kind = BannerKind::Error;
    }

    fn refresh_sessions(&mut self, cx: &mut Context<Self>) {
        let cwd = self.cwd.clone();
        let task = cx.background_spawn(async move {
            (model::scan_sessions(&cwd), model::scan_all_sessions(12, 8))
        });
        cx.spawn(async move |this, cx| {
            let (list, projects) = task.await;
            let _ = this.update(cx, |this, cx| {
                this.sessions = list;
                this.projects = projects;
                cx.notify();
            });
        })
        .detach();
    }

    fn switch_session_to(&mut self, path: &str, cx: &mut Context<Self>) {
        rpc::client(cx).request("switch_session", json!({ "sessionPath": path }));
        self.activity = "Switching session…".to_string();
        self.banner = None;
        cx.notify();
    }

    fn insert_prompt(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.composer.read(cx).value().to_string();
        let next = if current.trim().is_empty() {
            text.to_string()
        } else {
            format!("{current}\n{text}")
        };
        self.composer
            .update(cx, |state, cx| state.set_value(next, window, cx));
    }

    // ------------------------------------------------------------ dialogs

    /// Re-send the most recent user message.
    fn retry_last(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.status.streaming {
            self.warn_banner("pi is still working — stop it first");
            cx.notify();
            return;
        }
        let text = self
            .conv
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .map(|m| m.text())
            .unwrap_or_default();
        if text.trim().is_empty() {
            self.warn_banner("Nothing to retry yet");
            cx.notify();
            return;
        }
        self.status.streaming = true;
        self.activity = "Retrying".into();
        rpc::client(cx).request("prompt", json!({ "message": text }));
        cx.notify();
    }

    /// Detail view of token and cost accounting, including the last messages.
    fn open_stats_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stats = self.stats.clone();
        let messages: Vec<(String, String)> = self
            .conv
            .messages
            .iter()
            .rev()
            .take(12)
            .map(|m| {
                let usage = m
                    .usage
                    .as_ref()
                    .map(|u| {
                        format!(
                            "in {} · out {} · ${:.4}",
                            format_tokens(u.input),
                            format_tokens(u.output),
                            u.cost
                        )
                    })
                    .unwrap_or_else(|| m.stop.clone());
                (
                    format!(
                        "{} · {}",
                        m.role.label(),
                        if m.model.is_empty() {
                            String::new()
                        } else {
                            m.model.clone()
                        }
                    ),
                    usage,
                )
            })
            .collect();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let mut rows = v_flex().gap_1();
            rows = rows
                .child(field_row(&theme, "Input", format_tokens(stats.tokens_in)))
                .child(field_row(&theme, "Output", format_tokens(stats.tokens_out)))
                .child(field_row(
                    &theme,
                    "Cache read",
                    format_tokens(stats.cache_read),
                ))
                .child(field_row(
                    &theme,
                    "Total tokens",
                    format_tokens(stats.tokens_in + stats.tokens_out + stats.cache_read),
                ))
                .child(field_row(&theme, "Cost", format_cost(stats.cost)))
                .child(field_row(
                    &theme,
                    "Context",
                    match (stats.context_tokens, stats.context_window) {
                        (Some(tokens), context_window) if context_window > 0 => format!(
                            "{} / {}  ({:.1}%)",
                            format_tokens(tokens),
                            format_tokens(context_window),
                            stats.context_percent.unwrap_or(0.0)
                        ),
                        _ => "—".to_string(),
                    },
                ))
                .child(field_row(
                    &theme,
                    "Messages",
                    format!(
                        "{} user · {} assistant · {} tool",
                        stats.user_messages, stats.assistant_messages, stats.tool_calls
                    ),
                ));
            rows = rows.child(divider(&theme));
            for (label, detail) in messages.iter() {
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .text_xs()
                        .child(
                            div()
                                .w(px(150.))
                                .flex_shrink_0()
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(label.clone()),
                        )
                        .child(div().flex_1().truncate().child(detail.clone())),
                );
            }
            dialog.title("Token usage").w(px(460.)).child(rows).footer(
                DialogFooter::new()
                    .gap_2()
                    .child(DialogClose::new().child(Button::new("stats-close").label("Close"))),
            )
        });
    }

    /// Read-only view of the pi installation, packages and skills.
    fn open_skill_dialog(
        &mut self,
        name: String,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = model::skill_doc(&path);
        let title = format!("{name}  ·  {path}");
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(title.clone())
                .w(px(760.))
                .child(
                    div()
                        .id("skill-doc")
                        .max_h(px(560.))
                        .overflow_y_scroll()
                        .child(
                            TextView::markdown("skill-doc-md", doc.clone())
                                .selectable(true)
                                .scrollable(false),
                        ),
                )
                .footer(DialogFooter::new().gap_2().child(
                    DialogClose::new().child(Button::new("skill-close").label("Close").outline()),
                ))
        });
    }

    /// Skills pi reports for this workspace. `get_commands` is the authority —
    /// it has already applied pi's discovery rules (project dirs, user dirs,
    /// package skills) — so the on-disk scan is only a fallback for the window
    /// before pi answers, or when it is not running.
    fn skills(&self) -> Vec<model::SkillRef> {
        let reported: Vec<model::SkillRef> = self
            .commands
            .iter()
            .filter(|command| command.is_skill())
            .map(|command| model::SkillRef {
                name: command.skill_name(),
                path: command.path.clone(),
                scope: if command.scope.is_empty() {
                    "session".to_string()
                } else {
                    command.scope.clone()
                },
            })
            .collect();
        if reported.is_empty() {
            model::scan_skills(&self.cwd)
        } else {
            reported
        }
    }

    fn open_about_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let info = model::runtime_info(&self.cwd);
        let skills = self.skills();
        let session_id = self.status.session_id.clone();
        let disconnected = self.disconnected;
        let me = self.me.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let mut rows = v_flex().gap_1();
            rows = rows
                .child(field_row(&theme, "pi version", info.version.clone()))
                .child(field_row(
                    &theme,
                    "Default",
                    format!("{} / {}", info.provider, info.model),
                ))
                .child(field_row(
                    &theme,
                    "Thinking",
                    format!("{} · steering {}", info.thinking, info.steering_mode),
                ))
                .child(field_row(&theme, "Session", session_id.clone()))
                .child(field_row(
                    &theme,
                    "Connected",
                    if disconnected {
                        "no — pi exited".to_string()
                    } else {
                        "yes".to_string()
                    },
                ))
                .child(field_row(
                    &theme,
                    "Install",
                    truncate(&info.install_dir, 60),
                ))
                .child(field_row(
                    &theme,
                    "Settings",
                    truncate(&info.settings_path, 60),
                ))
                .child(divider(&theme));
            rows = rows.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("PACKAGES ({})", info.packages.len())),
            );
            for package in &info.packages {
                rows = rows.child(
                    div()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .child(package.clone()),
                );
            }
            rows = rows.child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("SKILLS ({})", skills.len())),
            );
            if skills.is_empty() {
                rows = rows.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("none found"),
                );
            }
            for skill in &skills {
                let name = skill.name.clone();
                let path = skill.path.clone();
                let label = format!("{}  ·  {}", skill.name, skill.scope);
                let me_open = me.clone();
                rows = rows.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .child(label.clone()),
                        )
                        .child(
                            Button::new(format!("skill-{name}"))
                                .ghost()
                                .xsmall()
                                .label("view")
                                .on_click(move |_: &ClickEvent, window, cx| {
                                    window.close_dialog(cx);
                                    let name = name.clone();
                                    let path = path.clone();
                                    let _ = me_open.update(cx, |app, cx| {
                                        app.open_skill_dialog(name, path, window, cx)
                                    });
                                }),
                        ),
                );
            }
            if !info.providers.is_empty() {
                rows = rows.child(
                    div()
                        .pt_1()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("PROVIDERS ({})", info.providers.len())),
                );
                for (id, kind, models) in &info.providers {
                    rows = rows.child(field_row(&theme, id, format!("{kind} · {models} models")));
                }
            }
            rows = rows.child(
                div()
                    .pt_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("MCP SERVERS ({})", info.mcp_servers.len())),
            );
            if info.mcp_servers.is_empty() {
                rows = rows.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("none configured"),
                );
            }
            for server in &info.mcp_servers {
                rows = rows.child(field_row(&theme, "server", server.clone()));
            }
            let dark = theme.mode.is_dark();
            rows = rows.child(
                h_flex()
                    .pt_2()
                    .gap_2()
                    .child(
                        Button::new("about-theme")
                            .small()
                            .outline()
                            .icon(if dark { IconName::Sun } else { IconName::Moon })
                            .label(if dark { "Light theme" } else { "Dark theme" })
                            .on_click(|_, _, cx| {
                                let next = if cx.theme().mode.is_dark() {
                                    ThemeMode::Light
                                } else {
                                    ThemeMode::Dark
                                };
                                Theme::change(next, None, cx);
                            }),
                    )
                    .child(
                        Button::new("about-reconnect")
                            .small()
                            .outline()
                            .icon(IconName::RefreshCw)
                            .label("Reconnect")
                            .on_click({
                                let me = me.clone();
                                move |_, window, cx| {
                                    let _ = me.update(cx, |app, cx| app.reconnect(window, cx));
                                }
                            }),
                    ),
            );
            dialog.title("pi runtime").w(px(520.)).child(rows).footer(
                DialogFooter::new()
                    .gap_2()
                    .child(DialogClose::new().child(Button::new("about-close").label("Close"))),
            )
        });
    }

    fn open_model_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let models = self.models.clone();
        let current = self.status.model.clone();
        let theme = cx.theme().clone();
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for info in &models {
                let selected = current
                    .as_ref()
                    .map(|c| c.provider == info.provider && c.id == info.id)
                    .unwrap_or(false);
                let row_provider = info.provider.clone();
                let row_id = info.id.clone();
                let caption = if info.provider.is_empty() {
                    format!(
                        "{} in · {} out · {} ctx",
                        format_cost(info.cost_in),
                        format_cost(info.cost_out),
                        format_tokens(info.context_window)
                    )
                } else {
                    format!(
                        "{} · {} in · {} out · {} ctx",
                        info.provider,
                        format_cost(info.cost_in),
                        format_cost(info.cost_out),
                        format_tokens(info.context_window)
                    )
                };
                let name_color = if selected {
                    theme.primary
                } else {
                    theme.foreground
                };
                rows.push(
                    v_flex()
                        .id(ElementId::Name(
                            format!("model-row-{}-{}", info.provider, info.id).into(),
                        ))
                        .w_full()
                        .gap_0p5()
                        .px_2()
                        .py_1p5()
                        .rounded_md()
                        .cursor_pointer()
                        .when(selected, |this| this.bg(theme.primary.opacity(0.1)))
                        .hover(|this| this.bg(theme.muted.opacity(0.7)))
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_medium()
                                        .text_color(name_color)
                                        .child(info.name.clone()),
                                )
                                .when(selected, |this| {
                                    this.child(
                                        Icon::new(IconName::Check)
                                            .xsmall()
                                            .text_color(theme.primary),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(caption),
                        )
                        .on_click(move |_, window, cx| {
                            rpc::client(cx).request(
                                "set_model",
                                json!({ "provider": row_provider, "modelId": row_id }),
                            );
                            window.close_dialog(cx);
                        })
                        .into_any_element(),
                );
            }
            let body: AnyElement = if rows.is_empty() {
                div()
                    .py_4()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("No models reported by the agent")
                    .into_any_element()
            } else {
                div()
                    .id("model-rows")
                    .max_h(px(460.))
                    .overflow_y_scroll()
                    .child(v_flex().gap_0p5().children(rows))
                    .into_any_element()
            };
            dialog.title("Select model").w(px(560.)).child(body)
        });
    }

    fn open_thinking_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let levels = if self.thinking_levels.is_empty() {
            vec![
                "off".to_string(),
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
            ]
        } else {
            self.thinking_levels.clone()
        };
        let current = self.status.thinking_level.clone();
        let theme = cx.theme().clone();
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for level in &levels {
                let value = level.clone();
                let selected = *level == current;
                let color = if selected {
                    theme.primary
                } else {
                    theme.foreground
                };
                rows.push(
                    h_flex()
                        .id(ElementId::Name(format!("thinking-row-{level}").into()))
                        .w_full()
                        .justify_between()
                        .items_center()
                        .px_2()
                        .h(px(32.))
                        .rounded_md()
                        .cursor_pointer()
                        .when(selected, |this| this.bg(theme.primary.opacity(0.1)))
                        .hover(|this| this.bg(theme.muted.opacity(0.7)))
                        .child(div().text_sm().text_color(color).child(level.clone()))
                        .when(selected, |this| {
                            this.child(
                                Icon::new(IconName::Check)
                                    .xsmall()
                                    .text_color(theme.primary),
                            )
                        })
                        .on_click(move |_, window, cx| {
                            rpc::client(cx)
                                .request("set_thinking_level", json!({ "level": value }));
                            window.close_dialog(cx);
                        })
                        .into_any_element(),
                );
            }
            dialog
                .title("Thinking level")
                .w(px(320.))
                .child(v_flex().gap_0p5().children(rows))
        });
    }

    fn open_compact_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.compact_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let run = input.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Compact session")
                .w(px(520.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Replace the transcript with a summary. Optionally steer what it keeps."),
                )
                .child(Textarea::new(&field).h(px(96.)))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(DialogClose::new().child(
                            Button::new("compact-cancel").outline().label("Cancel"),
                        ))
                        .child(DialogAction::new().child(
                            Button::new("compact-run")
                                .primary()
                                .label("Compact")
                                .on_click(move |_, window, cx| {
                                    let instructions =
                                        run.read(cx).value().trim().to_string();
                                    let mut params = json!({});
                                    if !instructions.is_empty() {
                                        params["customInstructions"] = json!(instructions);
                                    }
                                    rpc::client(cx).request("compact", params);
                                    window.close_dialog(cx);
                                }),
                        )),
                )
        });
    }

    fn open_bash_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.bash_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let run = input.clone();
            let run_hidden = input.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Run shell command")
                .w(px(560.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Output is added to the model context unless you hide it."),
                )
                .child(Textarea::new(&field).h(px(72.)))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(DialogClose::new().child(
                            Button::new("bash-cancel").outline().label("Cancel"),
                        ))
                        .child(DialogAction::new().child(
                            Button::new("bash-run-hidden")
                                .outline()
                                .label("Run hidden")
                                .on_click(move |_, window, cx| {
                                    let command = run_hidden.read(cx).value().trim().to_string();
                                    if !command.is_empty() {
                                        rpc::client(cx).request(
                                            "bash",
                                            json!({ "command": command, "excludeFromContext": true }),
                                        );
                                    }
                                    window.close_dialog(cx);
                                }),
                        ))
                        .child(DialogAction::new().child(
                            Button::new("bash-run").primary().label("Run").on_click(
                                move |_, window, cx| {
                                    let command = run.read(cx).value().trim().to_string();
                                    if !command.is_empty() {
                                        rpc::client(cx)
                                            .request("bash", json!({ "command": command }));
                                    }
                                    window.close_dialog(cx);
                                },
                            ),
                        )),
                )
        });
    }

    fn open_attach_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.path_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let add = input.clone();
            let me = me.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Attach image")
                .w(px(520.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Path to a PNG, JPEG, GIF or WebP file."),
                )
                .child(Input::new(&field).cleanable(true))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("attach-cancel").outline().label("Cancel")),
                        )
                        .child(
                            DialogAction::new().child(
                                Button::new("attach-add")
                                    .primary()
                                    .label("Attach")
                                    .on_click(move |_, window, cx| {
                                        let path = add.read(cx).value().trim().to_string();
                                        let loaded = load_image(&path);
                                        let _ = me.update(cx, |app, cx| {
                                            match loaded {
                                                Ok((mime, data)) => {
                                                    app.pending_images.push((path, mime, data));
                                                    app.banner = Some("Image attached".into());
                                                }
                                                Err(error) => app.banner = Some(error),
                                            }
                                            cx.notify();
                                        });
                                        window.close_dialog(cx);
                                    }),
                            ),
                        ),
                )
        });
    }

    fn open_rename_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.status.session_name.clone();
        let input = self.name_input.clone();
        input.update(cx, |state, cx| state.set_value(current.clone(), window, cx));
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let save = input.clone();
            let me = me.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Rename session")
                .w(px(460.))
                .child(Input::new(&field).cleanable(true))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("rename-cancel").outline().label("Cancel")),
                        )
                        .child(DialogAction::new().child(
                            Button::new("rename-save").primary().label("Save").on_click(
                                move |_, window, cx| {
                                    let name = save.read(cx).value().trim().to_string();
                                    let _ = me.update(cx, |app, cx| {
                                        if name.is_empty() {
                                            app.banner =
                                                Some("Session name cannot be empty".into());
                                        } else {
                                            rpc::client(cx).request(
                                                "set_session_name",
                                                json!({ "name": name }),
                                            );
                                            app.status.session_name = name;
                                        }
                                        cx.notify();
                                    });
                                    window.close_dialog(cx);
                                },
                            ),
                        )),
                )
        });
    }

    fn open_switch_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.path_input.clone();
        input.update(cx, |state, cx| state.set_value("", window, cx));
        let me = self.me.clone();
        let first_focus = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let field = input.clone();
            let open = input.clone();
            let me = me.clone();
            if first_focus.replace(false) {
                field.update(cx, |state, cx| state.focus(window, cx));
            }
            dialog
                .title("Switch session")
                .w(px(560.))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Path to a session JSONL file (absolute or relative)."),
                )
                .child(Input::new(&field).cleanable(true))
                .footer(
                    DialogFooter::new()
                        .gap_2()
                        .child(
                            DialogClose::new()
                                .child(Button::new("switch-cancel").outline().label("Cancel")),
                        )
                        .child(DialogAction::new().child(
                            Button::new("switch-open").primary().label("Open").on_click(
                                move |_, window, cx| {
                                    let path = open.read(cx).value().trim().to_string();
                                    let _ = me.update(cx, |app, cx| {
                                        if path.is_empty() {
                                            app.banner = Some("Session path is required".into());
                                        } else {
                                            rpc::client(cx).request(
                                                "switch_session",
                                                json!({ "sessionPath": path }),
                                            );
                                        }
                                        cx.notify();
                                    });
                                    window.close_dialog(cx);
                                },
                            ),
                        )),
                )
        });
    }

    fn open_fork_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let points = self.fork_points.clone();
        window.open_dialog(cx, move |dialog, _window, _cx| {
            let rows: Vec<Button> = points
                .iter()
                .rev()
                .take(40)
                .map(|point| {
                    let entry = point.entry_id.clone();
                    let label = truncate(&point.text, 90);
                    Button::new(format!("fork-{}", entry))
                        .ghost()
                        .small()
                        .w_full()
                        .label(if label.is_empty() {
                            "(empty message)".to_string()
                        } else {
                            label
                        })
                        .on_click(move |_, window, cx| {
                            rpc::client(cx).request("fork", json!({ "entryId": entry }));
                            window.close_dialog(cx);
                        })
                })
                .collect();
            let body: AnyElement = if rows.is_empty() {
                div()
                    .p_2()
                    .text_sm()
                    .text_color(_cx.theme().muted_foreground)
                    .child("No user messages in this session yet.")
                    .into_any_element()
            } else {
                v_flex().gap_0p5().children(rows).into_any_element()
            };
            dialog.title("Fork from a message").w(px(560.)).child(
                div()
                    .id("fork-rows")
                    .max_h(px(440.))
                    .overflow_y_scroll()
                    .child(body),
            )
        });
    }

    // ------------------------------------------------------------ render

    fn render_message(&self, ix: usize, _window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme().clone();
        if ix >= self.conv.rows() {
            return self.welcome(&theme).into_any_element();
        }
        let Some(msg) = self.conv.row(ix) else {
            return div().into_any_element();
        };
        if msg.role == Role::Compaction {
            return self.compaction_view(msg, &theme, cx);
        }
        let user = msg.role == Role::User;
        let mut body = v_flex().w_full().gap_2().min_w_0();
        for (bi, block) in msg.blocks.iter().enumerate() {
            let key = format!("{}-{}", msg.id, bi);
            match block {
                Block::Text(text) => {
                    let view = TextView::markdown(format!("md-{key}"), text.clone())
                        .selectable(true)
                        .text_sm();
                    let _ = user;
                    body = body.child(view);
                }
                Block::Thinking(text) => {
                    body = body.child(self.thinking_view(&key, text, &theme, cx));
                }
                Block::Tool(call) => {
                    body = body.child(self.tool_view(&key, call, &theme, cx));
                }
                Block::ToolResult {
                    name,
                    text,
                    is_error,
                    ..
                } => {
                    body = body.child(self.tool_result_view(name, text, *is_error, &theme));
                }
                Block::Image(mime) => {
                    body = body.child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .px_3()
                            .py_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("[image attached · {mime}]")),
                    );
                }
            }
        }

        let mut meta = h_flex().gap_2().items_center().text_xs();
        meta = meta.child(
            h_flex()
                .gap_1()
                .items_center()
                .text_color(if user {
                    theme.muted_foreground
                } else {
                    theme.primary
                })
                .child(
                    Icon::new(match msg.role {
                        Role::User => IconName::User,
                        Role::Assistant => IconName::Bot,
                        Role::Bash => IconName::Terminal,
                        Role::System => IconName::Info,
                        _ => IconName::MessageSquare,
                    })
                    .xsmall(),
                )
                .child(msg.role.label()),
        );
        if msg.role == Role::Bash && !msg.label.is_empty() {
            meta = meta.child(
                div()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(format!("$ {}", truncate(&msg.label, 80))),
            );
        }
        if !msg.model.is_empty() {
            meta = meta.child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(truncate(&msg.model, 40)),
            );
        }
        if let Some(usage) = &msg.usage {
            meta = meta.child(
                div()
                    .text_color(theme.muted_foreground)
                    .child(usage.summary()),
            );
        }
        if msg.streaming {
            meta = meta.child(
                div()
                    .text_color(theme.primary)
                    .child(if self.status.compacting {
                        "compacting…"
                    } else {
                        "streaming…"
                    }),
            );
        }
        if let Some(error) = &msg.error {
            meta = meta.child(div().text_color(theme.danger).child(truncate(error, 80)));
        }
        if msg.stop == "error" {
            meta = meta.child(div().text_color(theme.danger).child("error"));
        }

        let copy_id = msg.id.clone();
        let copy_text = msg.text();
        meta = meta.child(
            Button::new(format!("copy-{}", copy_id))
                .ghost()
                .xsmall()
                .icon(IconName::Copy)
                .tooltip("Copy message")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copy_text.clone()));
                }),
        );

        if user {
            h_flex()
                .w_full()
                .justify_end()
                .child(
                    v_flex()
                        .max_w(px(760.))
                        .min_w_0()
                        .gap_1()
                        .items_end()
                        .child(meta)
                        .child(
                            div()
                                .bg(theme.secondary)
                                .rounded(theme.radius_lg)
                                .px_4()
                                .py_2()
                                .child(body),
                        ),
                )
                .into_any_element()
        } else {
            v_flex()
                .w_full()
                .gap_1()
                .child(meta)
                .child(body)
                .into_any_element()
        }
    }

    fn compaction_view(&self, msg: &model::Msg, theme: &Theme, _cx: &App) -> AnyElement {
        let key = format!("compact:{}", msg.id);
        let toggle_key = key.clone();
        let expanded = self.conv.is_expanded(&key);
        let me = self.me.clone();
        let text = msg
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Text(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let headline = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#'))
            .unwrap_or("Previous turns were summarized to free context.");
        let mut header = h_flex().gap_2().items_center().px_3().py_2();
        header = header
            .child(
                Icon::new(IconName::Layers)
                    .xsmall()
                    .text_color(theme.warning),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.foreground)
                    .truncate()
                    .child(if expanded {
                        "Session compacted".to_string()
                    } else {
                        format!("Session compacted · {}", truncate(headline, 90))
                    }),
            );
        if !msg.label.is_empty() {
            header = header.child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(msg.label.clone()),
            );
        }
        header = header.child(
            Button::new(format!("compact-toggle-{}", msg.id))
                .ghost()
                .xsmall()
                .icon(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .tooltip(if expanded {
                    "Hide summary"
                } else {
                    "Show summary"
                })
                .on_click(move |_, _, cx| {
                    let key = toggle_key.clone();
                    let _ = me.update(cx, |app, cx| {
                        app.conv.toggle_expanded(&key);
                        cx.notify();
                    });
                }),
        );
        let mut card = v_flex()
            .w_full()
            .min_w_0()
            .rounded_md()
            .border_1()
            .border_color(theme.warning.opacity(0.45))
            .bg(theme.warning.opacity(0.07))
            .child(header);
        if expanded {
            card = card.child(
                div().px_3().pb_3().child(
                    TextView::markdown(format!("md-{key}"), text)
                        .selectable(true)
                        .text_xs(),
                ),
            );
        }
        card.into_any_element()
    }

    fn thinking_view(&self, key: &str, text: &str, theme: &Theme, cx: &App) -> AnyElement {
        let expanded = self.conv.is_expanded(&format!("thinking:{key}"));
        let me = self.me.clone();
        let key_owned = format!("thinking:{key}");
        let preview = truncate(text.lines().next().unwrap_or_default(), 90);
        let mut card = v_flex()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted.opacity(0.3));
        card = card.child(
            Button::new(format!("thinking-toggle-{key}"))
                .ghost()
                .xsmall()
                .w_full()
                .icon(if expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .label(if expanded {
                    "Thinking".to_string()
                } else {
                    format!("Thinking · {preview}")
                })
                .on_click(move |_, _, cx| {
                    let key = key_owned.clone();
                    let _ = me.update(cx, |app, cx| {
                        app.conv.toggle_expanded(&key);
                        cx.notify();
                    });
                }),
        );
        if expanded {
            card = card.child(
                div().px_3().pb_3().child(
                    TextView::markdown(format!("md-{key}"), text.to_string())
                        .selectable(true)
                        .text_xs(),
                ),
            );
        } else {
            let _ = cx;
        }
        card.into_any_element()
    }

    fn tool_view(&self, key: &str, call: &model::ToolCall, theme: &Theme, cx: &App) -> AnyElement {
        let expanded = self.conv.is_expanded(&format!("tool:{key}"));
        let me = self.me.clone();
        let key_owned = format!("tool:{key}");
        let status_color = match call.status {
            ToolStatus::Running => theme.warning,
            ToolStatus::Done => theme.success,
            ToolStatus::Error => theme.danger,
        };
        let mut card = v_flex()
            .rounded_md()
            .border_1()
            .border_color(if call.status == ToolStatus::Error {
                theme.danger.opacity(0.5)
            } else {
                theme.border
            })
            .bg(theme.popover.opacity(0.55))
            .overflow_hidden();
        card = card.child(
            h_flex()
                .px_2()
                .py_1()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child(Icon::new(tool_icon(&call.name)).xsmall()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_medium()
                        .child(if call.name.is_empty() {
                            "tool".to_string()
                        } else {
                            call.name.clone()
                        }),
                )
                .child(
                    div()
                        .px_2()
                        .rounded_full()
                        .bg(status_color.opacity(0.14))
                        .text_color(status_color)
                        .text_xs()
                        .child(call.status.label()),
                )
                .child(div().flex_1())
                .when(call.duration_ms > 0, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{}ms", call.duration_ms)),
                    )
                })
                .child(
                    Button::new(format!("tool-toggle-{key}"))
                        .ghost()
                        .xsmall()
                        .icon(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .on_click(move |_, _, cx| {
                            let key = key_owned.clone();
                            let _ = me.update(cx, |app, cx| {
                                app.conv.toggle_expanded(&key);
                                cx.notify();
                            });
                        }),
                ),
        );
        let args = truncate(&call.args, if expanded { 8000 } else { 220 });
        if !args.trim().is_empty() {
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .px_3()
                    .py_2()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(args),
            );
        }
        if !call.output.trim().is_empty() {
            let output = truncate(&call.output, if expanded { 60_000 } else { 700 });
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .px_3()
                    .py_2()
                    .when(call.is_error, |this| this.text_color(theme.danger))
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .child(output),
            );
        }
        let _ = cx;
        card.into_any_element()
    }

    fn tool_result_view(
        &self,
        name: &str,
        text: &str,
        is_error: bool,
        theme: &Theme,
    ) -> AnyElement {
        v_flex()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .px_3()
            .py_2()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(
                        Icon::new(if is_error {
                            IconName::CircleX
                        } else {
                            IconName::Check
                        })
                        .xsmall(),
                    )
                    .child(format!("result · {name}")),
            )
            .child(
                div()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .when(is_error, |this| this.text_color(theme.danger))
                    .child(truncate(text, 400)),
            )
            .into_any_element()
    }

    fn welcome(&self, theme: &Theme) -> Div {
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .p_8()
            .child(Icon::new(IconName::Bot).large().text_color(theme.primary))
            .child(div().text_xl().font_semibold().child("pi"))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(format!("Working in {}", self.cwd)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .mt_2()
                    .child(
                        Button::new("starter-explain")
                            .outline()
                            .small()
                            .label("Explain this codebase")
                            .on_click({
                                let me = self.me.clone();
                                move |_, window, cx| {
                                    let _ = me.update(cx, |app, cx| {
                                        app.insert_prompt(
                                            "Explain this codebase's architecture.",
                                            window,
                                            cx,
                                        );
                                    });
                                }
                            }),
                    )
                    .child(
                        Button::new("starter-next")
                            .outline()
                            .small()
                            .label("What should we build next?")
                            .on_click({
                                let me = self.me.clone();
                                move |_, window, cx| {
                                    let _ = me.update(cx, |app, cx| {
                                        app.insert_prompt(
                                            "Review the workspace and suggest the next step.",
                                            window,
                                            cx,
                                        );
                                    });
                                }
                            }),
                    ),
            )
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let model_name = self
            .status
            .model
            .as_ref()
            .map(|m| m.display())
            .unwrap_or_else(|| "No model".to_string());
        let session_name = if self.status.session_name.is_empty() {
            "Untitled session".to_string()
        } else {
            self.status.session_name.clone()
        };
        let dark = theme.mode.is_dark();

        h_flex()
            .h(px(48.))
            .flex_shrink_0()
            .px_3()
            .gap_2()
            .items_center()
            .bg(theme.title_bar)
            .border_b_1()
            .border_color(theme.title_bar_border)
            .child(
                Button::new("toggle-sidebar")
                    .ghost()
                    .small()
                    .icon(IconName::PanelLeft)
                    .tooltip("Commands")
                    .selected(self.show_sidebar)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ToggleSidebar, window, cx)
                    })),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(Icon::new(IconName::Bot).small().text_color(theme.primary))
                    .child(
                        Button::new("session-name")
                            .ghost()
                            .small()
                            .label(session_name)
                            .tooltip("Rename session")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Rename, window, cx)
                            })),
                    ),
            )
            .child(div().flex_1())
            .child(
                Button::new("cycle-model-prev")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronLeft)
                    .tooltip("Cycle model")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::CycleModel, window, cx)
                    })),
            )
            .child(
                Button::new("pick-model")
                    .ghost()
                    .small()
                    .icon(IconName::Cpu)
                    .label(truncate(&model_name, 40))
                    .tooltip("Select model")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::PickModel, window, cx)
                    })),
            )
            .child(
                Button::new("cycle-thinking")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ArrowLeftRight)
                    .tooltip("Cycle thinking level")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::CycleThinking, window, cx)
                    })),
            )
            .child(
                Button::new("pick-thinking")
                    .ghost()
                    .small()
                    .icon(IconName::Brain)
                    .label(if self.status.thinking_level.is_empty() {
                        "off".to_string()
                    } else {
                        self.status.thinking_level.clone()
                    })
                    .tooltip("Thinking level")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::PickThinking, window, cx)
                    })),
            )
            .child(self.context_chip(&theme))
            .child(
                Button::new("new-session")
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .tooltip("New session")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::NewSession, window, cx)
                    })),
            )
            .child(
                Button::new("fork-session")
                    .ghost()
                    .small()
                    .icon(IconName::GitFork)
                    .tooltip("Fork from a message")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Fork, window, cx)
                    })),
            )
            .child(
                Button::new("toggle-theme")
                    .ghost()
                    .small()
                    .icon(if dark { IconName::Sun } else { IconName::Moon })
                    .tooltip(if dark { "Light theme" } else { "Dark theme" })
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ToggleTheme, window, cx)
                    })),
            )
            .child(
                Button::new("about")
                    .ghost()
                    .small()
                    .icon(IconName::Settings)
                    .tooltip("pi runtime & settings")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::About, window, cx)
                    })),
            )
            .child(
                Button::new("toggle-inspector")
                    .ghost()
                    .small()
                    .icon(IconName::PanelRight)
                    .tooltip("Inspector")
                    .selected(self.show_inspector)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ToggleInspector, window, cx)
                    })),
            )
    }

    fn context_chip(&self, theme: &Theme) -> Div {
        let percent = if self.stats.context_window > 0 {
            self.stats.percent()
        } else {
            0.0
        };
        let color = if percent > 90.0 {
            theme.danger
        } else if percent > 70.0 {
            theme.warning
        } else {
            theme.primary
        };
        h_flex()
            .gap_2()
            .items_center()
            .child(
                Progress::new("context-progress")
                    .value(percent)
                    .color(color)
                    .w(px(64.)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("{percent:.0}%")),
            )
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let mut rows: Vec<Div> = Vec::new();
        for command in &self.commands {
            let name = command.name.clone();
            let description = command.description.clone();
            let source = command.source.clone();
            let mut row = v_flex().gap_0().child(
                Button::new(format!("command-{name}"))
                    .ghost()
                    .xsmall()
                    .w_full()
                    .label(format!("/{name}"))
                    .on_click(cx.listener({
                        let name = name.clone();
                        move |this, _: &ClickEvent, window, cx| {
                            this.insert_prompt(&format!("/{name} "), window, cx);
                        }
                    })),
            );
            if !description.is_empty() || !source.is_empty() {
                let mut caption = h_flex().px_2().gap_1().text_xs();
                if !source.is_empty() {
                    caption = caption.child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(source.to_string()),
                    );
                }
                if !description.is_empty() {
                    caption = caption.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(description),
                    );
                }
                row = row.child(caption);
            }
            rows.push(row);
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .px_2()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("No slash commands reported by the agent."),
            );
        }

        let mut session_rows: Vec<AnyElement> = Vec::new();
        let mut seen = 0usize;
        for (project_ix, project) in self.projects.iter().enumerate() {
            let is_here = !project.cwd.is_empty() && project.cwd == self.cwd;
            session_rows.push(
                h_flex()
                    .px_2()
                    .pt_1()
                    .gap_1()
                    .items_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(div().min_w_0().truncate().child(if is_here {
                        format!("{} (here)", project.label)
                    } else {
                        project.label.clone()
                    }))
                    .child(div().flex_1())
                    .child(format!("{}", project.sessions.len()))
                    .into_any_element(),
            );
            for session in &project.sessions {
                let path = session.path.clone();
                let current =
                    !self.status.session_file.is_empty() && self.status.session_file == path;
                session_rows.push(
                    Button::new(format!("session-{project_ix}-{seen}"))
                        .ghost()
                        .xsmall()
                        .w_full()
                        .selected(current)
                        .label(truncate(&session.title, 28))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.switch_session_to(&path, cx)
                        }))
                        .into_any_element(),
                );
                seen += 1;
            }
        }
        if self.projects.is_empty() {
            for (ix, session) in self.sessions.iter().enumerate() {
                let path = session.path.clone();
                let current =
                    !self.status.session_file.is_empty() && self.status.session_file == path;
                session_rows.push(
                    Button::new(format!("session-{ix}"))
                        .ghost()
                        .xsmall()
                        .w_full()
                        .selected(current)
                        .label(truncate(&session.title, 30))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.switch_session_to(&path, cx)
                        }))
                        .into_any_element(),
                );
            }
        }

        v_flex()
            .w(px(232.))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(theme.sidebar_border)
            .bg(theme.sidebar)
            .p_2()
            .gap_1()
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .justify_between()
                    .items_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("SESSIONS")
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(format!(
                                "{}",
                                self.projects
                                    .iter()
                                    .map(|p| p.sessions.len())
                                    .sum::<usize>()
                                    .max(self.sessions.len())
                            ))
                            .child(
                                Button::new("refresh-sessions")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::RefreshCw)
                                    .tooltip("Rescan session files")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.refresh_sessions(cx)
                                    })),
                            )
                            .child(
                                Button::new("new-session")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Plus)
                                    .tooltip("New session")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.action(UiAction::NewSession, window, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("session-list")
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .child(v_flex().gap_0().children(session_rows)),
            )
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .justify_between()
                    .items_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("COMMANDS")
                    .child(format!("{}", self.commands.len())),
            )
            .child(
                div()
                    .id("command-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(v_flex().gap_0p5().children(rows)),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .pt_1()
                    .child(
                        Button::new("sidebar-bash")
                            .ghost()
                            .xsmall()
                            .w_full()
                            .icon(IconName::Terminal)
                            .label("Run bash")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Bash, window, cx)
                            })),
                    )
                    .child(
                        Button::new("sidebar-switch")
                            .ghost()
                            .xsmall()
                            .w_full()
                            .icon(IconName::FolderOpen)
                            .label("Switch session")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::SwitchSession, window, cx)
                            })),
                    ),
            )
    }

    fn transcript(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let entity = cx.entity().clone();
        let scroller = MessageScroller::new(
            "transcript",
            self.scroller.clone(),
            move |ix, window, cx| entity.update(cx, |app, cx| app.render_message(ix, window, cx)),
        )
        .scrollbar(true)
        .jump_button(true)
        .with_bottom_fade(theme.background);

        v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .bg(theme.background)
            .child(scroller)
    }

    fn composer_view(&self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let streaming = self.status.streaming;
        let mut chips: Vec<Div> = Vec::new();
        for text in self.steering.iter() {
            chips.push(self.queue_chip("steer", text, theme.info));
        }
        for text in self.follow_up.iter() {
            chips.push(self.queue_chip("next", text, theme.warning));
        }
        for (path, _, _) in self.pending_images.iter() {
            let name = PathBuf::from(path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.clone());
            chips.push(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_2()
                    .rounded_full()
                    .bg(theme.muted)
                    .text_xs()
                    .child(Icon::new(IconName::Image).xsmall())
                    .child(name),
            );
        }

        let mut box_view = v_flex()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(if self.status.streaming {
                theme.primary.opacity(0.45)
            } else {
                theme.border
            })
            .bg(theme.popover)
            .p_2()
            .gap_1()
            .child(Textarea::new(&self.composer).h(px(68.)).appearance(false))
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_1()
                    .child(
                        Button::new("attach")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Image)
                            .tooltip("Attach image")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::AttachImage, window, cx)
                            })),
                    )
                    .child(
                        Button::new("paste-image")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Clipboard)
                            .tooltip("Paste image from clipboard (Ctrl+Shift+V)")
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.paste_image(cx)),
                            ),
                    )
                    .child(
                        Button::new("open-bash")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Terminal)
                            .tooltip("Run bash")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Bash, window, cx)
                            })),
                    )
                    .child(
                        Button::new("compact")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Layers)
                            .tooltip("Compact session")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Compact, window, cx)
                            })),
                    )
                    .child(div().flex_1())
                    .when(streaming, |this| {
                        this.child(
                            Button::new("queue-follow-up")
                                .small()
                                .outline()
                                .icon(IconName::CornerUpRight)
                                .label("Queue")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.submit(Submit::FollowUp, window, cx)
                                })),
                        )
                        .child(
                            Button::new("stop")
                                .small()
                                .danger()
                                .icon(IconName::CircleStop)
                                .label("Stop")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.action(UiAction::Stop, window, cx)
                                })),
                        )
                    })
                    .when(!streaming, |this| {
                        this.child(
                            Button::new("send")
                                .small()
                                .primary()
                                .icon(IconName::ArrowUp)
                                .label("Send")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.submit(Submit::Send, window, cx)
                                })),
                        )
                    }),
            );

        if !chips.is_empty() {
            box_view = box_view.child(
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .px_1()
                    .children(chips)
                    .child(div().flex_1())
                    .child(
                        Button::new("clear-queue")
                            .ghost()
                            .xsmall()
                            .icon(IconName::X)
                            .tooltip("Clear queued messages")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::ClearQueue, window, cx)
                            })),
                    ),
            );
        }

        v_flex()
            .flex_shrink_0()
            .px_4()
            .pb_3()
            .pt_2()
            .gap_2()
            .when_some(self.banner.clone(), |this, banner| {
                let (color, icon) = match self.banner_kind {
                    BannerKind::Info => (theme.info, IconName::Info),
                    BannerKind::Warning => (theme.warning, IconName::TriangleAlert),
                    BannerKind::Error => (theme.danger, IconName::CircleAlert),
                };
                this.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(color.opacity(0.1))
                        .text_xs()
                        .text_color(color)
                        .child(Icon::new(icon).xsmall())
                        .child(div().flex_1().min_w_0().child(banner))
                        .child(
                            Button::new("dismiss-banner")
                                .ghost()
                                .xsmall()
                                .icon(IconName::X)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.banner = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .children(self.widget_rows("aboveEditor", &theme))
            .child(box_view)
            .children(self.widget_rows("belowEditor", &theme))
            .child(
                h_flex()
                    .justify_between()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(self.cwd.to_string())
                    .child({
                        let hint = if streaming {
                            "Enter steers · Ctrl+Enter queues"
                        } else {
                            "Enter to send · Ctrl+Enter to queue · ! for bash"
                        };
                        if self.activity.is_empty() {
                            hint.to_string()
                        } else {
                            format!("{hint}  ·  {}", self.activity)
                        }
                    }),
            )
    }

    fn widget_rows(&self, placement: &str, theme: &Theme) -> Vec<AnyElement> {
        self.widgets
            .iter()
            .filter(|(_, place, _)| place == placement)
            .map(|(_, _, lines)| {
                v_flex()
                    .px_1()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .children(lines.iter().map(|line| div().child(line.clone())))
                    .into_any_element()
            })
            .collect()
    }

    fn queue_chip(&self, tag: &str, text: &str, color: Hsla) -> Div {
        h_flex()
            .gap_1()
            .items_center()
            .px_2()
            .rounded_full()
            .bg(color.opacity(0.12))
            .text_xs()
            .text_color(color)
            .child(tag.to_string())
            .child(truncate(text, 48))
    }

    fn inspector(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let selected = match self.inspector_tab {
            InspectorTab::Session => 0,
            InspectorTab::Tree => 1,
            InspectorTab::Bash => 2,
        };
        let tabs = TabBar::new("inspector-tabs")
            .selected_index(selected)
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                let action = match index {
                    1 => UiAction::TabTree,
                    2 => UiAction::TabBash,
                    _ => UiAction::TabSession,
                };
                this.action(action, window, cx);
            }))
            .child(Tab::new().label("Session"))
            .child(Tab::new().label("Tree"))
            .child(Tab::new().label("Bash"));

        v_flex()
            .w(px(316.))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(div().px_2().pt_2().child(tabs))
            .child({
                let body: AnyElement = match self.inspector_tab {
                    InspectorTab::Session => self.inspector_session(&theme, cx).into_any_element(),
                    InspectorTab::Tree => self.inspector_tree(&theme, cx).into_any_element(),
                    InspectorTab::Bash => self.inspector_bash(&theme, cx).into_any_element(),
                };
                body
            })
    }

    fn inspector_session(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let percent = self.stats.percent();
        let mut rows: Vec<Div> = Vec::new();
        rows.push(field_row(
            theme,
            "Session",
            if self.status.session_name.is_empty() {
                "Untitled".to_string()
            } else {
                self.status.session_name.clone()
            },
        ));
        rows.push(field_row(
            theme,
            "Id",
            truncate(&self.status.session_id, 20),
        ));
        rows.push(field_row(
            theme,
            "Model",
            self.status
                .model
                .as_ref()
                .map(|m| m.display())
                .unwrap_or_default(),
        ));
        rows.push(field_row(
            theme,
            "Thinking",
            self.status.thinking_level.clone(),
        ));
        rows.push(field_row(theme, "Cwd", truncate(&self.cwd, 28)));
        rows.push(field_row(
            theme,
            "Messages",
            format!(
                "{} user · {} assistant · {} tools",
                self.stats.user_messages, self.stats.assistant_messages, self.stats.tool_calls
            ),
        ));
        rows.push(field_row(
            theme,
            "Tokens",
            format!(
                "{} in · {} out",
                model::format_tokens(self.stats.tokens_in),
                model::format_tokens(self.stats.tokens_out)
            ),
        ));
        if self.stats.cache_read > 0 {
            rows.push(field_row(
                theme,
                "Cache read",
                model::format_tokens(self.stats.cache_read),
            ));
        }
        rows.push(field_row(
            theme,
            "Cost",
            model::format_cost(self.stats.cost),
        ));
        if self.stats.context_window > 0 {
            rows.push(field_row(
                theme,
                "Context",
                format!(
                    "{:.0}% of {}",
                    percent,
                    model::format_tokens(self.stats.context_window)
                ),
            ));
        }
        rows.push(field_row(
            theme,
            "Auto-compact",
            on_off(self.status.auto_compaction),
        ));
        if self.status.compacting {
            rows.push(field_row(
                theme,
                "Compacting",
                if self.status.auto_compacting {
                    "automatic (context full)".to_string()
                } else {
                    "requested".to_string()
                },
            ));
        }
        if let Some(note) = &self.compaction_note {
            rows.push(field_row(theme, "Last compaction", truncate(note, 40)));
        }
        rows.push(field_row(
            theme,
            "Auto-retry",
            on_off(self.status.auto_retry),
        ));

        let mut actions = v_flex().gap_1().pt_2();
        actions = actions
            .child(
                Button::new("compact-now")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Layers)
                    .label("Compact…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Compact, window, cx)
                    })),
            )
            .child(
                Button::new("export-html")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Download)
                    .label("Export HTML")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::ExportHtml, window, cx)
                    })),
            )
            .child(
                Button::new("clone-session")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Copy)
                    .label("Clone session")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Clone, window, cx)
                    })),
            )
            .when(self.disconnected, |this| {
                this.child(
                    Button::new("reconnect")
                        .small()
                        .danger()
                        .w_full()
                        .icon(IconName::RefreshCw)
                        .label("Reconnect to pi")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.action(UiAction::Reconnect, window, cx)
                        })),
                )
            })
            .child(
                Button::new("retry-turn")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::RotateCcw)
                    .label("Retry last turn")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Retry, window, cx)
                    })),
            )
            .child(
                Button::new("token-details")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Gauge)
                    .label("Token details…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Stats, window, cx)
                    })),
            )
            .child(
                Button::new("copy-last-reply")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Copy)
                    .label("Copy last reply")
                    .tooltip("Copy the authoritative last assistant reply")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::CopyLastReply, window, cx)
                    })),
            )
            .child(
                Button::new("refresh")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::RefreshCw)
                    .label("Refresh")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Refresh, window, cx)
                    })),
            )
            .child(
                divider(theme).child(
                    Button::new("retry-abort")
                        .small()
                        .ghost()
                        .w_full()
                        .label("Abort retry")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.action(UiAction::AbortRetry, window, cx)
                        })),
                ),
            );

        let mut toggles = v_flex().gap_1().pt_2();
        toggles = toggles
            .child(
                Switch::new("auto-compaction")
                    .checked(self.status.auto_compaction)
                    .label("Auto-compaction")
                    .on_change(|checked, _, cx| {
                        rpc::client(cx)
                            .request("set_auto_compaction", json!({ "enabled": *checked }));
                    }),
            )
            .child(
                Switch::new("auto-retry")
                    .checked(self.status.auto_retry)
                    .label("Auto-retry")
                    .on_change(|checked, _, cx| {
                        rpc::client(cx).request("set_auto_retry", json!({ "enabled": *checked }));
                    }),
            );

        v_flex()
            .id("inspector-session")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .gap_2()
            .child(v_flex().gap_0().children(rows))
            .child(toggles)
            .child(actions)
            .child(
                h_flex()
                    .gap_1()
                    .pt_1()
                    .child(
                        Button::new("steering-mode")
                            .xsmall()
                            .outline()
                            .w_full()
                            .label(format!("Steer: {}", dash(&self.status.steering_mode)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                let next = if this.status.steering_mode == "all" {
                                    "one-at-a-time"
                                } else {
                                    "all"
                                };
                                rpc::client(cx)
                                    .request("set_steering_mode", json!({ "mode": next }));
                                this.status.steering_mode = next.to_string();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("followup-mode")
                            .xsmall()
                            .outline()
                            .w_full()
                            .label(format!("Queue: {}", dash(&self.status.follow_up_mode)))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                let next = if this.status.follow_up_mode == "all" {
                                    "one-at-a-time"
                                } else {
                                    "all"
                                };
                                rpc::client(cx)
                                    .request("set_follow_up_mode", json!({ "mode": next }));
                                this.status.follow_up_mode = next.to_string();
                                cx.notify();
                            })),
                    ),
            )
    }

    fn inspector_tree(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        for entry in &self.tree {
            let indent = 8.0 * entry.depth as f32;
            rows.push(
                h_flex()
                    .id(format!("tree-{}", entry.id))
                    .gap_1()
                    .items_center()
                    .py_0p5()
                    .pl(px(indent))
                    .text_xs()
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(entry_icon(&entry.kind)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(if entry.depth == 0 {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .child(truncate(&entry.label, 60)),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("No entries yet.")
                    .into_any_element(),
            );
        }
        let mut entry_rows: Vec<Div> = Vec::new();
        for entry in &self.entries {
            entry_rows.push(
                v_flex()
                    .py_1()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .text_xs()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(entry_icon(&entry.kind)),
                            )
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(truncate(&entry.id, 10)),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(entry.kind.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(truncate(&entry.preview, 90)),
                    ),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .p_2()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_xs()
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.muted_foreground)
                            .child("SESSION TREE"),
                    )
                    .child(
                        Button::new("entries-load")
                            .ghost()
                            .xsmall()
                            .label("entries")
                            .tooltip("Load session entries")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::LoadEntries, window, cx)
                            })),
                    )
                    .child(
                        Button::new("tree-refresh")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .tooltip("Refresh tree")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.action(UiAction::Refresh, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .id("inspector-tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_0p5()
                    .child(v_flex().gap_0().children(rows)),
            )
            .when(!self.entries.is_empty(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("SESSION ENTRIES  {}", self.entries.len())),
                )
                .child(
                    div()
                        .id("inspector-entries")
                        .max_h(px(200.))
                        .flex_shrink_0()
                        .overflow_y_scroll()
                        .child(v_flex().gap_0().children(entry_rows)),
                )
            })
    }

    fn inspector_bash(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<Div> = Vec::new();
        for record in self.bash_log.iter().rev() {
            let status_color = if record.running {
                theme.warning
            } else if record.exit_code.unwrap_or(0) == 0 {
                theme.success
            } else {
                theme.danger
            };
            rows.push(
                v_flex()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .p_2()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .text_xs()
                            .child(Icon::new(IconName::Terminal).xsmall())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme.mono_font_family.clone())
                                    .child(truncate(&record.command, 70)),
                            )
                            .child(div().text_color(status_color).child(if record.running {
                                "running".to_string()
                            } else {
                                format!("exit {}", record.exit_code.unwrap_or(-1))
                            }))
                            .when(record.running, |this| {
                                this.child(
                                    Button::new(format!("abort-bash-{}", record.id))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::X)
                                        .tooltip("Cancel command")
                                        .on_click(cx.listener(
                                            |this, _: &ClickEvent, window, cx| {
                                                this.action(UiAction::AbortBash, window, cx)
                                            },
                                        )),
                                )
                            }),
                    )
                    .when(!record.output.trim().is_empty(), |this| {
                        this.child(
                            div()
                                .max_h(px(160.))
                                .overflow_hidden()
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(truncate(&record.output, 1600)),
                        )
                    }),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Run a shell command with the terminal button."),
            );
        }
        v_flex()
            .id("inspector-bash")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .gap_2()
            .child(
                Button::new("bash-new")
                    .small()
                    .outline()
                    .w_full()
                    .icon(IconName::Terminal)
                    .label("Run command…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Bash, window, cx)
                    })),
            )
            .child(v_flex().gap_2().children(rows))
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let state = if self.status.streaming {
            "Streaming"
        } else if self.status.compacting {
            "Compacting"
        } else if !self.activity.is_empty() {
            self.activity.as_str()
        } else {
            "Ready"
        };
        let color = if self.status.streaming || self.status.compacting {
            theme.primary
        } else if self.activity.is_empty() {
            theme.success
        } else {
            theme.warning
        };
        h_flex()
            .h(px(28.))
            .flex_shrink_0()
            .px_3()
            .gap_3()
            .items_center()
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(div().size_1p5().rounded_full().bg(color))
                    .child(state.to_string()),
            )
            .child(format!(
                "{} messages",
                self.conv.messages.len() + usize::from(self.conv.streaming.is_some())
            ))
            .children(
                self.status_entries
                    .iter()
                    .map(|(_, text)| div().child(text.clone())),
            )
            .when(self.status.pending > 0, |this| {
                this.child(format!("{} queued", self.status.pending))
            })
            .child(div().flex_1())
            .child(format!(
                "in {} · out {}",
                model::format_tokens(self.stats.tokens_in),
                model::format_tokens(self.stats.tokens_out)
            ))
            .child(
                self.status
                    .model
                    .as_ref()
                    .map(|m| m.provider.clone())
                    .unwrap_or_default()
                    .to_string(),
            )
            .child(
                Button::new("open-settings")
                    .ghost()
                    .xsmall()
                    .icon(IconName::SlidersHorizontal)
                    .tooltip("Session settings")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.action(UiAction::Settings, window, cx)
                    })),
            )
    }
}

impl Drop for PiApp {
    fn drop(&mut self) {
        self.client.shutdown();
    }
}

impl Render for PiApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .key_context("PiApp")
            .on_action(cx.listener(|this, _: &AbortRun, window, cx| this.interrupt(window, cx)))
            .on_action(cx.listener(|this, _: &NewSessionShortcut, window, cx| {
                this.action(UiAction::NewSession, window, cx)
            }))
            .on_action(cx.listener(|this, _: &RefreshShortcut, _, cx| this.refresh(cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebarShortcut, _, cx| {
                this.show_sidebar = !this.show_sidebar;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleInspectorShortcut, _, cx| {
                this.show_inspector = !this.show_inspector;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleThemeShortcut, window, cx| {
                this.action(UiAction::ToggleTheme, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CycleModelShortcut, window, cx| {
                this.action(UiAction::CycleModel, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PasteImageShortcut, _, cx| this.paste_image(cx)))
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(theme.font_family.clone())
            .text_sm()
            .child(self.header(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .when(self.show_sidebar, |this| this.child(self.sidebar(cx)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .h_full()
                            .child(self.transcript(cx))
                            .child(self.composer_view(window, cx)),
                    )
                    .when(self.show_inspector, |this| this.child(self.inspector(cx))),
            )
            .child(self.status_bar(cx))
    }
}

// ---------------------------------------------------------------- helpers

fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn truncate(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}…")
}

fn tool_icon(name: &str) -> IconName {
    match name {
        "bash" | "shell" => IconName::Terminal,
        "read" => IconName::FileText,
        "edit" | "write" | "apply_patch" => IconName::FilePen,
        "grep" | "search" | "web_search" | "source_check" => IconName::Search,
        "find" | "glob" | "ls" => IconName::FolderOpen,
        "fetch" | "fetch_content" => IconName::Download,
        "task" | "agent" => IconName::Bot,
        "todo" | "todo_write" => IconName::CircleCheck,
        _ => IconName::Wrench,
    }
}

fn entry_icon(kind: &str) -> IconName {
    match kind {
        "message" => IconName::MessageSquare,
        "compaction" | "branch_summary" => IconName::Layers,
        "model_change" => IconName::Cpu,
        "thinking_level_change" => IconName::Brain,
        "session_info" => IconName::Info,
        "label" => IconName::Tag,
        _ => IconName::Circle,
    }
}

fn entry_label(entry: &Value) -> String {
    match model::s(entry, "type").as_str() {
        "message" => {
            let message = entry.get("message").cloned().unwrap_or(Value::Null);
            let role = model::s(&message, "role");
            let mut preview = String::new();
            match message.get("content") {
                Some(Value::String(text)) => preview = truncate(text, 80),
                Some(Value::Array(items)) => {
                    for item in items {
                        if model::s(item, "type") == "text" {
                            preview = truncate(&model::s(item, "text"), 80);
                            break;
                        }
                    }
                }
                _ => {}
            }
            if preview.is_empty() {
                role
            } else {
                format!("{role}: {preview}")
            }
        }
        "compaction" => "compaction summary".to_string(),
        "branch_summary" => "branch summary".to_string(),
        "model_change" => format!("model → {}", model::s(entry, "modelId")),
        "thinking_level_change" => format!("thinking → {}", model::s(entry, "thinkingLevel")),
        "session_info" => format!("session → {}", model::s(entry, "name")),
        "label" => model::s(entry, "label"),
        other => other.to_string(),
    }
}

/// Copy the clipboard image to a temporary PNG and return its bytes.
#[cfg(target_os = "windows")]
fn read_clipboard_png() -> Option<Vec<u8>> {
    let path = std::env::temp_dir().join("pi-gpui-clipboard.png");
    let _ = std::fs::remove_file(&path);
    let target = path.display().to_string().replace(char::from(92), "/");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms;         Add-Type -AssemblyName System.Drawing;         $img=[System.Windows.Forms.Clipboard]::GetImage();         if ($img -ne $null) {{ $img.Save('{target}', [System.Drawing.Imaging.ImageFormat]::Png); $img.Dispose(); 'ok' }}"
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script])
        .output()
        .ok()?;
    if !String::from_utf8_lossy(&output.stdout).contains("ok") {
        return None;
    }
    std::fs::read(&path).ok()
}

#[cfg(not(target_os = "windows"))]
fn read_clipboard_png() -> Option<Vec<u8>> {
    None
}

/// Condense one `get_entries` entry into a display row.
fn entry_row(value: &Value) -> EntryRow {
    let kind = model::s(value, "type");
    let preview = if let Some(message) = value.get("message") {
        let id = model::s(value, "id");
        let msg = Msg::from_value(message, id);
        let text = msg.text().replace(char::from(10), " ");
        format!("{}: {}", msg.role.label(), truncate(&text, 90))
    } else if let Some(custom) = value.get("customType").and_then(|v| v.as_str()) {
        format!("{custom}  {}", truncate(&model::s(value, "summary"), 70))
    } else if let Some(summary) = value.get("summary").and_then(|v| v.as_str()) {
        truncate(summary, 100)
    } else if value.get("provider").is_some() {
        format!(
            "{} / {}",
            model::s(value, "provider"),
            model::s(value, "modelId")
        )
    } else {
        model::s(value, "name")
    };
    EntryRow {
        id: model::s(value, "id"),
        kind,
        preview,
    }
}

fn flatten_tree(nodes: &[Value], depth: usize, out: &mut Vec<EntryInfo>) {
    for node in nodes {
        let entry = node.get("entry").cloned().unwrap_or(Value::Null);
        out.push(EntryInfo {
            id: model::s(&entry, "id"),
            kind: model::s(&entry, "type"),
            label: entry_label(&entry),
            depth,
        });
        if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
            flatten_tree(children, depth + 1, out);
        }
    }
}

fn field_row(theme: &Theme, label: &str, value: String) -> Div {
    h_flex()
        .w_full()
        .gap_2()
        .py_0p5()
        .child(
            div()
                .w(px(84.))
                .flex_shrink_0()
                .truncate()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .font_medium()
                .text_color(theme.foreground)
                .child(value),
        )
}

fn divider(theme: &Theme) -> Div {
    div().border_t_1().border_color(theme.border).pt_1()
}

fn on_off(value: bool) -> String {
    if value { "on" } else { "off" }.to_string()
}

fn dash(value: &str) -> String {
    if value.is_empty() {
        "-".to_string()
    } else {
        value.to_string()
    }
}

fn load_image(path: &str) -> Result<(String, String), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Image path is required".into());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("Cannot read image: {error}"))?;
    let mime = match PathBuf::from(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => return Err("Unsupported image type (png, jpg, gif, webp)".into()),
    };
    Ok((mime.to_string(), rpc::base64(&bytes)))
}

#[allow(dead_code)]
fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
