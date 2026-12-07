//! The pi desktop workspace.
//!
//! Dependency direction: `app` (views + interaction) depends on `model`
//! (plain protocol data) and on `rpc` (process + JSONL transport); `model`
//! never touches GPUI and `rpc` never touches views.
//!
mod actions;
mod cards;
mod dialogs;
mod panes;
mod platform;
mod transport;
mod util;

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
    menu::{DropdownMenu as _, PopupMenuItem},
    message_scroller::{MessageScroller, MessageScrollerState},
    progress::Progress,
    switch::Switch,
    text::TextView,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;

use crate::model::{
    self, BashRecord, Block, CmdInfo, Conversation, EntryInfo, ForkPoint, Msg, Role, Stats, Status,
    ToolStatus, format_cost, format_tokens,
};
use crate::rpc::{self, ClientEvent, ClientGlobal, PiClient};
use transport::PromptRollback;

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
    Bash,
}

/// Which face of the one session the center column shows. Both views read the
/// same RPC data; switching never touches pi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum View {
    #[default]
    Conversation,
    Trajectory,
}

/// Which slice of the session log the tree dialog lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TreeView {
    All,
    Turns,
    Tools,
}

impl TreeView {
    const ALL: [TreeView; 3] = [TreeView::All, TreeView::Turns, TreeView::Tools];

    fn label(self) -> &'static str {
        match self {
            TreeView::All => "All",
            TreeView::Turns => "Turns",
            TreeView::Tools => "Tools",
        }
    }

    /// `None` keeps every row.
    fn wants(self, row: &model::EntryRow) -> bool {
        match self {
            TreeView::All => true,
            TreeView::Turns => matches!(row.lane(), model::Lane::Input | model::Lane::Model),
            TreeView::Tools => row.lane() == model::Lane::Tool,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
    Settings,
    Compact,
    Bash,
    AttachImage,
    Rename,
    Fork,
    Clone,
    ExportHtml,
    /// Open or reveal the file the last export wrote.
    OpenExportFile,
    RevealExportFile,
    AbortRetry,
    ToggleTheme,
    ToggleSidebar,
    ToggleInspector,
    TabSession,
    TabBash,
    AbortBash,
    Reconnect,
    Stats,
    /// Pick the directory pi runs in (restarts the child in it).
    PickWorkdir,
    CycleModel,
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
    /// Read-only index of pi's session store (`crate::session_index`).
    sessions: Vec<crate::session_index::IndexedSession>,
    /// Files the last scan skipped and why (never a silent drop).
    index_diagnostics: Vec<String>,
    /// How many session files the last scan looked at.
    index_files: usize,
    /// cwd pi reported for the open session, when it could be confirmed.
    session_cwd: Option<String>,
    /// Read-only view of pi's settings, models and trust store.
    pi_config: Option<crate::pi_files::PiConfig>,
    /// `pi --version`, when the CLI answered.
    pi_version: Option<String>,
    /// Project files a prompt can mention with `@`, relative to `cwd`.
    mention_files: Vec<String>,
    mention_loading: bool,
    /// Which prompt-menu row the arrows have moved to.
    menu_index: usize,
    /// GPUI's own preferences, stored separately from pi's settings.
    prefs: model::Prefs,
    /// True while a background scan of pi's files runs.
    facts_loading: bool,
    /// Search text for the session list.
    session_filter: Entity<InputState>,
    /// How the sidebar groups, orders, folds and filters sessions.
    ws: model::ViewState,
    /// True when the sidebar's search box is revealed.
    search_open: bool,
    /// Session file being dragged for a manual reorder.
    dragging: Option<String>,
    /// Session whose name to set once pi has switched to it.
    pending_rename: Option<String>,
    /// Workspace key the rename dialog is editing.
    ws_rename_key: Option<String>,
    tree: Vec<EntryInfo>,
    entries: Vec<EntryRow>,
    fork_points: Vec<ForkPoint>,
    bash_log: Vec<BashRecord>,
    steering: Vec<String>,
    follow_up: Vec<String>,
    /// Prompts submitted while pi compacted, replayed once it finishes.
    held: model::HeldQueue,
    pending_images: Vec<(String, String, String)>, // path, mime, base64
    cwd: String,
    banner: Option<String>,
    banner_kind: BannerKind,
    activity: String,
    show_sidebar: bool,
    show_inspector: bool,
    inspector_tab: InspectorTab,
    /// Conversation or trajectory; a display choice only.
    view: View,
    /// Which lane the tree dialog lists.
    tree_view: TreeView,
    /// Search box inside the tree dialog.
    tree_filter: Entity<InputState>,
    _tree_filter: Option<Subscription>,
    composer: Entity<TextareaState>,
    scroller: Entity<MessageScrollerState>,
    name_input: Entity<InputState>,
    path_input: Entity<InputState>,
    bash_input: Entity<TextareaState>,
    compact_input: Entity<TextareaState>,
    ext_input: Entity<TextareaState>,
    /// Target path for `export_html`, prefilled with the project-relative default.
    export_input: Entity<InputState>,
    status_entries: Vec<(String, String)>,
    widgets: Vec<(String, String, Vec<String>)>,
    disconnected: bool,
    last_rows: usize,
    /// Last compaction outcome, shown in the session inspector.
    compaction_note: Option<String>,
    /// Newest entry id we already have, used as the `since` cursor.
    entries_cursor: Option<String>,
    /// Session file the rows above belong to, so a switch starts a fresh list.
    entries_session: String,
    /// Set while an incremental `get_entries` answer is outstanding.
    entries_since: Option<String>,
    /// File the last successful `export_html` wrote.
    last_export: Option<String>,
    /// Attempt counters from `summarization_retry_scheduled`.
    summary_retry: Option<(u64, u64)>,
    /// Last line that failed to parse, so repeated noise only warns once.
    last_bad_line: Option<String>,
    /// Requests whose response still has to be applied, keyed by `rpc-N`.
    pending: HashMap<String, PromptRollback>,
    /// Extension-UI dialogs pi is still waiting for.
    ext_requests: model::ExtRequestTable,
    /// The extension dialog currently in front, if any.
    open_ext_dialog: Option<String>,
    /// Set between asking for another session and its response, so events that
    /// still belong to the session we are leaving are ignored. Also bumps the
    /// session generation used to discard stale session-scoped answers.
    session_switch: model::SessionSwitch,
    /// Session generation each session-scoped request was sent at, keyed by
    /// `rpc-N`, so an answer for the session being left is dropped.
    session_requests: HashMap<String, u64>,
    /// Editor content when a `clear_queue` went out, keyed by `rpc-N`. Queued
    /// text is only written back when the editor still holds this content.
    queue_snapshots: HashMap<String, String>,
    /// The Esc/Stop flow currently running, so it stays `clear_queue` → `abort`.
    stop: model::StopFlow,
    /// Newest unanswered `set_steering_mode` / `set_follow_up_mode` /
    /// `set_session_name` request. pi answers those without a payload, so the
    /// value on screen only follows `get_state`, and an answer to a superseded
    /// request must not be applied.
    steering_request: model::Latest,
    follow_up_request: model::Latest,
    rename_request: model::Latest,
    /// Session-scoped answers dropped because a switch had started.
    stale_responses: usize,
    /// Last response that arrived for a request we no longer track.
    last_late_response: Option<String>,
    late_responses: usize,
    me: WeakEntity<PiApp>,
    /// The app-wide keystroke interceptor that hands the menu its keys.
    _menu_keys: Option<Subscription>,
}

/// One session-log entry, as returned by the `get_entries` RPC command.
pub(crate) use crate::model::EntryRow;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BannerKind {
    Info,
    Warning,
    Error,
}

// ------------------------------------------------------------ extension ui

impl PiApp {
    /// Answer an extension dialog exactly once. `None` means pi already resolved
    /// it (timeout) or the user closed it, so nothing is sent.
    pub(super) fn respond_extension_ui(
        &mut self,
        id: &str,
        payload: Value,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.ext_requests.resolve(id).is_none() {
            return false;
        }
        if self.open_ext_dialog.as_deref() == Some(id) {
            self.open_ext_dialog = None;
        }
        rpc::client(cx).send(payload);
        true
    }

    /// Dismiss an extension dialog the user closed, telling pi why.
    pub(super) fn cancel_extension_ui(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        self.respond_extension_ui(id, model::extension_cancel_payload(id), cx)
    }

    /// pi's own timeout fired: close our dialog without answering.
    pub(super) fn expire_extension_ui(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ext_requests.expire(id).is_none() {
            return;
        }
        let mine = self.open_ext_dialog.as_deref() == Some(id);
        if mine {
            self.open_ext_dialog = None;
            window.close_dialog(cx);
        }
        self.warn_banner("Extension prompt timed out before an answer was given");
        cx.notify();
    }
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
        let export_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Path to a .html file"));

        let prefs = model::Prefs::load();
        let ws = prefs.workspace.clone();
        let mut app = Self {
            client,
            conv: Conversation::default(),
            status: Status::default(),
            stats: Stats::default(),
            models: Vec::new(),
            thinking_levels: Vec::new(),
            commands: Vec::new(),
            sessions: Vec::new(),
            index_diagnostics: Vec::new(),
            index_files: 0,
            session_cwd: None,
            pi_config: None,
            pi_version: None,
            mention_files: Vec::new(),
            mention_loading: false,
            menu_index: 0,
            prefs,
            facts_loading: false,
            session_filter: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Search sessions and workspaces")
            }),
            ws,
            search_open: false,
            dragging: None,
            pending_rename: None,
            ws_rename_key: None,
            tree: Vec::new(),
            entries: Vec::new(),
            fork_points: Vec::new(),
            bash_log: Vec::new(),
            steering: Vec::new(),
            follow_up: Vec::new(),
            held: model::HeldQueue::default(),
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
            view: View::Conversation,
            tree_view: TreeView::All,
            tree_filter: cx.new(|cx| InputState::new(window, cx).placeholder("Filter entries")),
            _tree_filter: None,
            composer,
            scroller,
            name_input,
            path_input,
            bash_input,
            compact_input,
            ext_input,
            export_input,
            status_entries: Vec::new(),
            widgets: Vec::new(),
            disconnected: launch_error.is_some(),
            last_rows: 1,
            compaction_note: None,
            entries_cursor: None,
            entries_session: String::new(),
            entries_since: None,
            last_export: None,
            summary_retry: None,
            last_bad_line: None,
            pending: HashMap::new(),
            ext_requests: model::ExtRequestTable::default(),
            open_ext_dialog: None,
            session_switch: model::SessionSwitch::default(),
            session_requests: HashMap::new(),
            queue_snapshots: HashMap::new(),
            stop: model::StopFlow::default(),
            steering_request: model::Latest::default(),
            follow_up_request: model::Latest::default(),
            rename_request: model::Latest::default(),
            stale_responses: 0,
            last_late_response: None,
            late_responses: 0,
            me: cx.entity().downgrade(),
            _menu_keys: None,
        };

        cx.subscribe_in(
            &app.composer,
            window,
            |this, _editor, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { secondary, .. } => {
                    let submit = if *secondary {
                        Submit::FollowUp
                    } else {
                        Submit::Send
                    };
                    this.submit(submit, window, cx);
                }
                // The menu above the prompt follows every keystroke: `/` names,
                // `@` paths, and the hint when the prompt is empty.
                InputEvent::Change => {
                    // A new query starts its own list from the top.
                    this.menu_index = 0;
                    cx.notify()
                }
                _ => {}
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

        // GPUI's own settings are applied before the first paint and are
        // stored apart from pi's configuration (see `model::Prefs`).
        app.show_sidebar = app.prefs.show_sidebar;
        app.show_inspector = app.prefs.show_inspector;
        app.apply_appearance(cx);
        app.load_facts(cx);
        app.load_mention_files(cx);

        let composer = app.composer.clone();
        composer.update(cx, |state, cx| state.focus(window, cx));

        app._menu_keys = Some(app.intercept_menu_keys(cx));
        let tree_filter = app.tree_filter.clone();
        app._tree_filter = Some(cx.subscribe_in(
            &tree_filter,
            window,
            |_app, _input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        app.refresh(cx);
        match launch_error {
            Some(error) => app.fail_banner(error),
            None => app.banner = None,
        }
        app
    }
}

impl PiApp {
    /// Apply the stored theme mode and text scale to the theme.
    pub(super) fn apply_appearance(&self, cx: &mut Context<Self>) {
        let mode = if self.prefs.dark() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, None, cx);
        let font = px(self.prefs.font_size);
        let mono = px(self.prefs.mono_font_size);
        Theme::update(cx, |theme| {
            theme.font_size = font;
            theme.mono_font_size = mono;
        });
    }

    /// Persist GPUI's preferences. Failures only warn: a read-only config
    /// directory must not stop the user from changing the theme.
    pub(super) fn save_prefs(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = self.prefs.save() {
            self.warn_banner(format!("Could not save GPUI settings: {error}"));
        }
        self.apply_appearance(cx);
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
                            .child(self.view_tabs(cx))
                            .child(match self.view {
                                View::Conversation => self.transcript(cx).flex_1().min_h_0(),
                                View::Trajectory => self.trajectory(cx).flex_1().min_h_0(),
                            })
                            .child(self.composer_view(window, cx)),
                    )
                    .when(self.show_inspector, |this| this.child(self.inspector(cx))),
            )
            .child(self.status_bar(cx))
    }
}
