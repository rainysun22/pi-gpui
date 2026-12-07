//! User intent: `UiAction` dispatch, prompt/bash submission and banner state.
//! Every agent action below is one of pi's RPC commands; the client keeps no
//! agent state of its own.

use super::*;

/// What the prompt menu hands back when a row (or Enter) is taken.
#[derive(Clone)]
pub(super) enum MenuPick {
    /// A `/` command: a TUI built-in the client stands in for, or one pi runs.
    Command(model::PromptEntry),
    /// A project file for `@`.
    File(String),
}

impl PiApp {
    // ------------------------------------------------------------ actions

    pub(super) fn action(&mut self, action: UiAction, window: &mut Window, cx: &mut Context<Self>) {
        let needs_pi = matches!(
            action,
            UiAction::NewSession
                | UiAction::Stop
                | UiAction::ClearQueue
                | UiAction::AbortRetry
                | UiAction::AbortBash
                | UiAction::CycleModel
                | UiAction::CopyLastReply
                | UiAction::LoadEntries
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
                self.begin_session_switch();
                client.request("new_session", json!({}));
            }
            UiAction::Stop => self.stop_run(cx),
            UiAction::Reconnect => self.reconnect(window, cx),
            UiAction::Stats => self.open_stats_dialog(window, cx),
            UiAction::Settings => self.open_settings_dialog(window, cx),
            UiAction::ClearQueue => {
                self.request_clear_queue(cx);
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
            UiAction::CopyLastReply => {
                client.request("get_last_assistant_text", json!({}));
            }
            UiAction::LoadEntries => {
                // With a cursor this is an incremental query (`since`), so a
                // second click only fetches what pi appended meanwhile.
                let incremental = self.entries_cursor.is_some();
                self.load_entries(false, cx);
                self.say(if incremental {
                    "Loading new session entries…"
                } else {
                    "Loading session entries…"
                });
            }
            UiAction::PickWorkdir => self.open_workdir_dialog(window, cx),
            UiAction::Compact => self.open_compact_dialog(window, cx),
            UiAction::Bash => self.open_bash_dialog(window, cx),
            UiAction::AttachImage => self.open_attach_dialog(window, cx),
            UiAction::Rename => self.open_rename_dialog(window, cx),
            UiAction::Fork => {
                self.session_request("get_fork_messages", json!({}), cx);
                self.open_fork_dialog(window, cx);
            }
            UiAction::Clone => {
                self.begin_session_switch();
                client.request("clone", json!({}));
            }
            UiAction::ExportHtml => self.open_export_dialog(window, cx),
            UiAction::OpenExportFile => match self.last_export.clone() {
                Some(path) => match platform::open_path(&path) {
                    Ok(()) => self.say(format!("Opening {path}")),
                    Err(error) => self.warn_banner(error),
                },
                None => self.warn_banner("Nothing has been exported yet"),
            },
            UiAction::RevealExportFile => match self.last_export.clone() {
                Some(path) => match platform::reveal_path(&path) {
                    Ok(()) => self.say(format!("Showing {path}")),
                    Err(error) => self.warn_banner(error),
                },
                None => self.warn_banner("Nothing has been exported yet"),
            },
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
            UiAction::TabBash => self.inspector_tab = InspectorTab::Bash,
        }
        cx.notify();
    }

    pub(super) fn submit(&mut self, submit: Submit, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if !self.require_connection(cx) {
            return;
        }
        // The menu above the prompt is the TUI's: Enter takes the first entry
        // while a `/` name or `@` path is still being typed.
        if let Some(pick) = self.menu_selection(&text) {
            self.accept_menu(pick, window, cx);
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

        let images = std::mem::take(&mut self.pending_images);
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.deliver(submit, text, images, cx);
        cx.notify();
    }

    /// Hand one prompt to pi, or hold it until the running compaction ends.
    ///
    /// pi rejects a prompt for as long as a compaction runs, so the text is held
    /// and replayed from `compaction_end` instead of being lost to an error
    /// banner. Extension commands are the exception: pi runs those before that
    /// guard, so they go out immediately.
    fn deliver(
        &mut self,
        submit: Submit,
        text: String,
        images: Vec<(String, String, String)>,
        cx: &mut Context<Self>,
    ) {
        if self.status.compacting && !self.is_extension_command(&text) {
            self.held.push(text, images, submit == Submit::FollowUp);
            self.say("Queued until compaction ends");
            return;
        }
        self.send_prompt(submit, text, images, cx);
    }

    /// Send one prompt: a fresh one, or one that waited out a compaction.
    ///
    /// The editor is already cleared by the caller, so this stays callable from
    /// the event loop, where there is no window to write back to.
    fn send_prompt(
        &mut self,
        submit: Submit,
        text: String,
        images: Vec<(String, String, String)>,
        cx: &mut Context<Self>,
    ) {
        let mut params = json!({ "message": text });
        if !images.is_empty() {
            let payload: Vec<Value> = images
                .iter()
                .map(|(_, mime, data)| json!({ "type": "image", "mimeType": mime, "data": data }))
                .collect();
            params["images"] = json!(payload);
        }
        if self.status.streaming {
            params["streamingBehavior"] = match submit {
                Submit::Send => json!("steer"),
                Submit::FollowUp => json!("followUp"),
            };
        }
        let was_streaming = self.status.streaming;
        let rollback = PromptRollback {
            text: text.clone(),
            images,
            was_streaming,
        };
        let id = rpc::client(cx).request("prompt", params);
        self.pending.insert(id, rollback);
        // Optimistic, but every answer path rolls this back: `handled` by an
        // extension command, a failure, or a turn that just ended.
        self.status.streaming = true;
        self.activity = "Thinking".into();
        self.banner = None;
    }

    /// Whether `text` names a command pi reported through `get_commands`; pi
    /// executes those even while it compacts.
    fn is_extension_command(&self, text: &str) -> bool {
        let Some(name) = model::slash_command(text) else {
            return false;
        };
        self.commands.iter().any(|command| command.name == name)
    }

    /// Replay what was held while pi compacted, in submit order.
    ///
    /// Called on `compaction_end` and on any state read that reports compaction
    /// is over, so a missed event cannot strand the queue.
    pub(super) fn flush_held(&mut self, cx: &mut Context<Self>) {
        if self.held.is_empty() || self.status.compacting || !self.client.is_alive() {
            return;
        }
        for prompt in self.held.drain() {
            let submit = if prompt.follow_up {
                Submit::FollowUp
            } else {
                Submit::Send
            };
            self.send_prompt(submit, prompt.text, prompt.images, cx);
        }
        cx.notify();
    }

    /// Gate a command on a live pi process so the window says what is wrong
    /// instead of silently dropping the request.
    pub(super) fn require_connection(&mut self, cx: &mut Context<Self>) -> bool {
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

    pub(super) fn run_bash(&mut self, command: String, exclude: bool, cx: &mut Context<Self>) {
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

    pub(super) fn say(&mut self, message: impl Into<String>) {
        self.banner = Some(message.into());
        self.banner_kind = BannerKind::Info;
    }

    pub(super) fn warn_banner(&mut self, message: impl Into<String>) {
        self.banner = Some(message.into());
        self.banner_kind = BannerKind::Warning;
    }

    pub(super) fn fail_banner(&mut self, message: impl Into<String>) {
        self.banner = Some(message.into());
        self.banner_kind = BannerKind::Error;
    }

    /// Called before asking pi for another session, so events that still
    /// belong to the current one cannot leak into the next view.
    ///
    /// The rows and tree stay on screen until pi confirms the switch: a switch
    /// that is refused, fails, or is cancelled leaves the current session
    /// current, and clearing early would blank the view for it.
    pub(super) fn begin_session_switch(&mut self) {
        self.session_switch.begin();
        // Held prompts were typed for the session on screen; replaying them into
        // the one about to open would be wrong.
        if !self.held.is_empty() {
            self.warn_banner(format!(
                "Discarded {} message(s) held for the previous session",
                self.held.len()
            ));
            self.held.clear();
        }
    }

    /// Send a request whose answer describes the transcript on screen. The
    /// answer is dropped when a switch started after the request went out.
    pub(super) fn session_request(
        &mut self,
        command: &str,
        params: Value,
        cx: &mut Context<Self>,
    ) -> String {
        let generation = self.session_switch.generation();
        let id = rpc::client(cx).request(command, params);
        self.session_requests.insert(id.clone(), generation);
        id
    }

    /// Capture the editor and ask pi to empty its queue. The snapshot decides
    /// later whether queued text may be written back into the editor.
    pub(super) fn request_clear_queue(&mut self, cx: &mut Context<Self>) -> String {
        let snapshot = self.composer.read(cx).value().to_string();
        let id = rpc::client(cx).request("clear_queue", json!({}));
        self.queue_snapshots.insert(id.clone(), snapshot);
        id
    }

    /// Stop (`Esc` while streaming, or the Stop button): empty pi's queue
    /// first, then abort once the clear is answered. Sending both at once can
    /// let pi start a queued turn; repeated presses are ignored while the flow
    /// is running.
    pub(super) fn stop_run(&mut self, cx: &mut Context<Self>) {
        if self.stop.is_active() {
            return;
        }
        let id = self.request_clear_queue(cx);
        self.stop.begin(id);
        self.say("Stopping");
        cx.notify();
    }

    /// Flip the steering mode. pi's answer carries no payload, so the value on
    /// screen keeps showing the mode pi last reported until `get_state` names
    /// the new one; a failed request leaves it untouched.
    pub(super) fn toggle_steering_mode(&mut self, cx: &mut Context<Self>) {
        if self.steering_request.pending() {
            return;
        }
        let next = if self.status.steering_mode == "all" {
            "one-at-a-time"
        } else {
            "all"
        };
        let id = rpc::client(cx).request("set_steering_mode", json!({ "mode": next }));
        self.steering_request.issue(&id);
        cx.notify();
    }

    /// Same contract as [`Self::toggle_steering_mode`], for `follow_up_mode`.
    pub(super) fn toggle_follow_up_mode(&mut self, cx: &mut Context<Self>) {
        if self.follow_up_request.pending() {
            return;
        }
        let next = if self.status.follow_up_mode == "all" {
            "one-at-a-time"
        } else {
            "all"
        };
        let id = rpc::client(cx).request("set_follow_up_mode", json!({ "mode": next }));
        self.follow_up_request.issue(&id);
        cx.notify();
    }

    pub(super) fn switch_session_to(&mut self, path: &str, cx: &mut Context<Self>) {
        self.begin_session_switch();
        rpc::client(cx).request("switch_session", json!({ "sessionPath": path }));
        self.activity = "Switching session…".to_string();
        self.banner = None;
        cx.notify();
    }

    pub(super) fn insert_prompt(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.composer.read(cx).value().to_string();
        let next = if current.trim().is_empty() {
            text.to_string()
        } else {
            format!("{current}\n{text}")
        };
        self.composer
            .update(cx, |state, cx| state.set_value(next, window, cx));
    }

    /// Scan the project for mentionable files. Read-only, on a worker thread,
    /// and idempotent while a scan is already running.
    pub(super) fn load_mention_files(&mut self, cx: &mut Context<Self>) {
        if self.mention_loading {
            return;
        }
        self.mention_loading = true;
        let root = PathBuf::from(&self.cwd);
        let receiver = crate::file_index::list_async(root);
        cx.spawn(async move |this, cx| {
            let Ok(files) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                app.mention_loading = false;
                app.mention_files = files;
                cx.notify();
            });
        })
        .detach();
    }

    /// The relative paths a mention query matches, best first.
    pub(super) fn mention_matches(&self, query: &str, limit: usize) -> Vec<String> {
        crate::file_index::matching(&self.mention_files, query, limit)
    }

    /// Every row the prompt menu offers for what is typed so far.
    pub(super) fn menu_items(&self, text: &str) -> Vec<MenuPick> {
        const LIMIT: usize = 200;
        if let Some(query) = model::query(text) {
            return model::filter(&model::entries(&self.commands), query)
                .into_iter()
                .take(LIMIT)
                .map(MenuPick::Command)
                .collect();
        }
        match model::mention_query(text) {
            Some((_, query)) => self
                .mention_matches(&query, LIMIT)
                .into_iter()
                .map(MenuPick::File)
                .collect(),
            None => Vec::new(),
        }
    }

    /// The row Enter takes: the highlighted one, clamped to the list.
    pub(super) fn menu_selection(&self, text: &str) -> Option<MenuPick> {
        let items = self.menu_items(text);
        if items.is_empty() {
            return None;
        }
        items.get(self.menu_index.min(items.len() - 1)).cloned()
    }

    /// Take the menu keys before the editor binds them.
    ///
    /// The arrows, Tab and Enter all have bindings in the editor's own key
    /// context, and gpui dispatches a matched binding before it calls key
    /// listeners; the app-wide interceptor is the only hook that runs first.
    /// It stops propagation so the caret stays where it was.
    pub(super) fn intercept_menu_keys(&mut self, cx: &mut Context<Self>) -> Subscription {
        let me = self.me.clone();
        cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
            let Some(this) = me.upgrade() else {
                return;
            };
            let key = event.keystroke.key.clone();
            if !matches!(key.as_str(), "up" | "down" | "enter" | "tab" | "escape") {
                return;
            }
            let open = this.read(cx).composer_focused(window, cx);
            if !open {
                return;
            }
            let text = this.read(cx).composer.read(cx).value().to_string();
            if this.read(cx).menu_items(&text).is_empty() {
                return;
            }
            this.update(cx, |this, cx| this.menu_key(&event.keystroke, window, cx));
            cx.stop_propagation();
        })
    }

    /// Whether the prompt editor owns the focus right now.
    fn composer_focused(&self, window: &Window, cx: &App) -> bool {
        self.composer.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Keys the menu owns while it is open.
    pub(super) fn menu_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = keystroke.modifiers;
        if m.control || m.alt || m.platform || m.shift || m.function {
            return;
        }
        let text = self.composer.read(cx).value().to_string();
        let items = self.menu_items(&text);
        if items.is_empty() {
            return;
        }
        match keystroke.key.as_str() {
            "up" => {
                self.menu_index = self.menu_index.saturating_sub(1);
            }
            "down" => {
                if self.menu_index + 1 < items.len() {
                    self.menu_index += 1;
                }
            }
            "enter" | "tab" => {
                let index = self.menu_index.min(items.len() - 1);
                self.accept_menu(items[index].clone(), window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Take a menu entry: run a command, or write a path into the prompt.
    pub(super) fn accept_menu(
        &mut self,
        pick: MenuPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match pick {
            MenuPick::Command(entry) => {
                self.composer
                    .update(cx, |state, cx| state.set_value("", window, cx));
                self.run_prompt_entry(&entry, window, cx);
            }
            MenuPick::File(path) => {
                let text = self.composer.read(cx).value().to_string();
                let next = match model::mention_query(&text) {
                    Some((at, _)) => format!("{}@{} ", &text[..at], path),
                    None => format!("{text}@{path} "),
                };
                self.composer
                    .update(cx, |state, cx| state.set_value(next, window, cx));
            }
        }
        cx.notify();
    }

    /// Run one entry of the prompt menu.
    fn run_prompt_entry(
        &mut self,
        entry: &model::PromptEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = entry.action else {
            // pi's own command: send its name so pi runs it, exactly as the TUI
            // does after completing the name.
            self.deliver(Submit::Send, format!("/{}", entry.name), Vec::new(), cx);
            return;
        };
        use model::PromptAction as Action;
        match action {
            Action::Compact => self.action(UiAction::Compact, window, cx),
            Action::Rename => self.action(UiAction::Rename, window, cx),
            Action::Sessions => {
                self.show_sidebar = true;
                cx.notify();
            }
            Action::SessionInfo => {
                self.show_inspector = true;
                self.inspector_tab = InspectorTab::Session;
                cx.notify();
            }
            Action::Fork => self.action(UiAction::Fork, window, cx),
            Action::Clone => self.action(UiAction::Clone, window, cx),
            Action::ExportHtml => self.action(UiAction::ExportHtml, window, cx),
            Action::Refresh => self.refresh(cx),
            Action::Workdir => self.action(UiAction::PickWorkdir, window, cx),
            Action::Sidebar => self.action(UiAction::ToggleSidebar, window, cx),
            Action::Inspector => self.action(UiAction::ToggleInspector, window, cx),
            Action::Theme => self.action(UiAction::ToggleTheme, window, cx),
            Action::Stats => self.action(UiAction::Stats, window, cx),
            Action::ClearQueue => self.action(UiAction::ClearQueue, window, cx),
            Action::Stop => self.action(UiAction::Stop, window, cx),
            Action::CopyLastReply => self.action(UiAction::CopyLastReply, window, cx),
        }
    }

    // ------------------------------------------------------ suggestions

    /// Chips for the empty prompt, all derived from what pi reported: no chip
    /// appears unless a real RPC value, session file or trust record backs it.
    pub(super) fn suggest_items(&self, _cx: &App) -> Vec<model::SuggestItem> {
        let trusted = self
            .pi_config
            .as_ref()
            .and_then(|config| config.trust.as_ref())
            .and_then(|trust| trust.trusted());
        model::suggestions(
            &self.status,
            &self.stats,
            self.models.len(),
            trusted,
            self.sessions.len(),
        )
    }

    pub(super) fn run_suggestion(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.suggest_items(cx).into_iter().nth(index) else {
            return;
        };
        use model::SuggestAction as Action;
        match item.action {
            Action::Compact => self.action(UiAction::Compact, window, cx),
            Action::Stop => self.action(UiAction::Stop, window, cx),
            Action::ClearQueue => self.action(UiAction::ClearQueue, window, cx),
            Action::NewSession => self.action(UiAction::NewSession, window, cx),
            Action::Stats => self.action(UiAction::Stats, window, cx),
            Action::PickModel => self.open_model_dialog(window, cx),
            Action::AutoCompaction => {
                let next = !self.status.auto_compaction;
                if !self.require_connection(cx) {
                    return;
                }
                self.session_request("set_auto_compaction", json!({ "enabled": next }), cx);
                self.say(format!(
                    "Asking pi to turn auto-compaction {}…",
                    if next { "on" } else { "off" }
                ));
            }
            Action::AutoRetry => {
                let next = !self.status.auto_retry;
                if !self.require_connection(cx) {
                    return;
                }
                self.session_request("set_auto_retry", json!({ "enabled": next }), cx);
                self.say(format!(
                    "Asking pi to turn auto-retry {}…",
                    if next { "on" } else { "off" }
                ));
            }
            Action::Sessions => self.open_recent_sessions(window, cx),
            Action::Tree => {
                self.view = View::Trajectory;
                cx.notify();
            }
            Action::Trust => {
                // pi's trust decision belongs to pi: the client only points at
                // the command that records it.
                self.warn_banner(
                    "pi is ignoring this project's .pi/ files and project skills. Run /trust inside pi's own TUI to record a decision; this client does not write trust.json.",
                );
            }
        }
    }

    /// Recent sessions from the read-only index, newest first.
    pub(super) fn open_recent_sessions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut rows: Vec<(String, String, String)> = Vec::new();
        for session in self.sessions.iter().take(12) {
            rows.push((
                super::util::truncate(&session.label(), 64),
                format!(
                    "{} · {} msg · {}",
                    crate::session_index::ago(session.modified, crate::session_index::now_ms()),
                    session.messages,
                    super::util::truncate(&session.project(), 24)
                ),
                session.path.display().to_string(),
            ));
        }
        let me = self.me.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let body: AnyElement = if rows.is_empty() {
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("No session files in pi's store yet.")
                    .into_any_element()
            } else {
                v_flex()
                    .children(
                        rows.iter()
                            .enumerate()
                            .map(|(index, (label, caption, path))| {
                                let label = label.clone();
                                let caption = caption.clone();
                                let path = path.clone();
                                let me = me.clone();
                                let hover_bg = theme.muted.opacity(0.7);
                                v_flex()
                                    .id(ElementId::Name(format!("recent-session-{index}").into()))
                                    .w_full()
                                    .gap_0p5()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(move |this| this.bg(hover_bg))
                                    .child(div().text_sm().child(label))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(caption),
                                    )
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        let path = path.clone();
                                        let _ = me.update(cx, |app, cx| {
                                            if let Some(session) = app
                                                .sessions
                                                .iter()
                                                .find(|s| s.path.display().to_string() == path)
                                            {
                                                let session = session.clone();
                                                app.open_session(session, cx);
                                            }
                                        });
                                    })
                                    .into_any_element()
                            }),
                    )
                    .into_any_element()
            };
            dialog
                .title("Recent sessions")
                .w(px(560.))
                .child(body)
                .footer(
                    DialogFooter::new().gap_2().child(
                        DialogClose::new().child(Button::new("recent-close").label("Close")),
                    ),
                )
        });
    }

    // ------------------------------------------------------- pi's files

    /// Scan pi's session store, settings and trust store off the UI thread.
    /// Nothing here writes: it is the read-only side of the app.
    pub(super) fn load_facts(&mut self, cx: &mut Context<Self>) {
        if self.facts_loading {
            return;
        }
        self.facts_loading = true;
        let program = self.client.program().to_string();
        let cwd = PathBuf::from(&self.cwd);
        let receiver = crate::pi_files::load_async(program, cwd);
        cx.spawn(async move |this, cx| {
            let Ok(facts) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| app.apply_facts(facts, cx));
        })
        .detach();
    }

    pub(super) fn apply_facts(&mut self, facts: crate::pi_files::Facts, cx: &mut Context<Self>) {
        self.facts_loading = false;
        self.index_files = facts.index.files;
        self.sessions = facts.index.sessions.clone();
        self.index_diagnostics = facts.index.diagnostics.clone();
        if let Some(config) = &facts.config {
            // Keep the session store the index was read from in sync with the
            // configuration the settings page renders.
            self.pi_config = Some(config.clone());
        } else {
            self.pi_config = None;
        }
        self.pi_version = facts.version;
        if let Some(error) = facts.error {
            self.warn_banner(format!("Could not read pi's files: {error}"));
        }
        // If pi already has a session open, its header tells us the cwd. Only a
        // file that the index actually found counts as confirmation.
        if self.session_cwd.is_none() && !self.status.session_file.is_empty() {
            self.session_cwd = self
                .sessions
                .iter()
                .find(|session| session.path.display().to_string() == self.status.session_file)
                .and_then(|session| session.cwd.clone());
        }
        cx.notify();
    }

    /// Refresh just the session index (after a session command changed the
    /// store on disk) without touching the RPC connection.
    pub(super) fn refresh_sessions(&mut self, cx: &mut Context<Self>) {
        if self.facts_loading {
            return;
        }
        let root = self
            .pi_config
            .as_ref()
            .map(|config| config.sessions.clone())
            .unwrap_or_else(|| crate::pi_files::agent_dir().join("sessions"));
        self.facts_loading = true;
        let receiver = crate::session_index::scan_async(root);
        cx.spawn(async move |this, cx| {
            let Ok(index) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                app.facts_loading = false;
                app.index_files = index.files;
                app.sessions = index.sessions.clone();
                app.index_diagnostics = index.diagnostics.clone();
                cx.notify();
            });
        })
        .detach();
    }

    /// The live search text. Closing the box only hides it, so what was typed
    /// is still there when it reopens.
    pub(super) fn search_query(&self, cx: &Context<Self>) -> String {
        if self.search_open {
            self.session_filter.read(cx).value().to_string()
        } else {
            String::new()
        }
    }

    /// Workspaces (or the flat list) with the sessions the view settings allow.
    pub(super) fn workspace_groups(&self, cx: &Context<Self>) -> Vec<model::Group> {
        model::build(&self.sessions, &self.ws, &self.search_query(cx))
    }

    /// Persist the sidebar's view state next to the other GPUI preferences.
    pub(super) fn save_workspace(&mut self, cx: &mut Context<Self>) {
        self.prefs.workspace = self.ws.clone();
        if let Err(error) = self.prefs.save() {
            self.warn_banner(format!("Could not save the sidebar view: {error}"));
        }
        cx.notify();
    }

    pub(super) fn set_grouping(&mut self, grouping: model::Grouping, cx: &mut Context<Self>) {
        self.ws.grouping = grouping;
        self.save_workspace(cx);
    }

    pub(super) fn set_sort(&mut self, sort: model::Sort, cx: &mut Context<Self>) {
        self.ws.sort = sort;
        self.save_workspace(cx);
    }

    pub(super) fn set_archive_filter(
        &mut self,
        archive: model::ArchiveFilter,
        cx: &mut Context<Self>,
    ) {
        self.ws.archive = archive;
        self.save_workspace(cx);
    }

    pub(super) fn toggle_collapsed(&mut self, key: &str, cx: &mut Context<Self>) {
        self.ws.toggle_collapsed(key);
        self.save_workspace(cx);
    }

    pub(super) fn move_workspace(&mut self, key: &str, delta: isize, cx: &mut Context<Self>) {
        let keys: Vec<String> = self
            .workspace_groups(cx)
            .iter()
            .map(|group| group.key.clone())
            .collect();
        if self.ws.move_group(&keys, key, delta) {
            self.save_workspace(cx);
        }
    }

    /// Reveal or hide the search box. Hiding keeps the query; reopening puts
    /// the caret back in it.
    pub(super) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            self.search_open = false;
        } else {
            self.search_open = true;
            let filter = self.session_filter.clone();
            filter.update(cx, |state, cx| state.focus(window, cx));
        }
        cx.notify();
    }

    pub(super) fn rename_workspace_at(&mut self, key: &str, alias: &str, cx: &mut Context<Self>) {
        if self.ws.rename_workspace(key, alias) {
            self.save_workspace(cx);
        }
    }

    /// Archive is this client's own view state: pi 1.7.0 has no archived flag,
    /// so nothing about the session itself changes.
    pub(super) fn archive_session(&mut self, path: &str, archived: bool, cx: &mut Context<Self>) {
        self.ws.set_archived(path, archived);
        self.say(if archived {
            "Archived here — pi has no archive flag, so the session file is untouched"
        } else {
            "Moved back out of the archive"
        });
        self.save_workspace(cx);
    }

    pub(super) fn copy_session_id(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(id.to_string()));
        self.say(format!("Copied {id}"));
    }

    /// Rename the session on screen, or switch to the one named and rename it
    /// once pi has it open — pi only names the session that is current.
    pub(super) fn rename_session_at(
        &mut self,
        path: &str,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.status.session_file == path {
            self.open_rename_dialog(window, cx);
            return;
        }
        self.open_session_name_dialog(path, label, window, cx);
    }

    /// Register a directory as a workspace. The sessions in it stay pi's; this
    /// only remembers where the user wants to look.
    pub(super) fn add_workspace(
        &mut self,
        path: &str,
        alias: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let path = path.trim();
        if path.is_empty() {
            self.warn_banner("A workspace needs a directory");
            return false;
        }
        if !PathBuf::from(path).is_dir() {
            self.warn_banner(format!("Not a directory: {path}"));
            return false;
        }
        let key = model::key_of(Some(path));
        self.ws.added.insert(key.clone());
        if !alias.trim().is_empty() {
            self.ws
                .aliases
                .insert(key.clone(), alias.trim().to_string());
        }
        self.ws.expand(&key);
        self.save_workspace(cx);
        let label = self.ws.label_for(Some(path));
        self.say(format!("Added {label}"));
        true
    }

    /// Manual ordering: drop `moved` before `target` inside one workspace.
    pub(super) fn drop_session(&mut self, moved: &str, target: &str, cx: &mut Context<Self>) {
        self.dragging = None;
        if self.ws.drop_before(&self.sessions, moved, target) {
            self.ws.sort = model::Sort::Manual;
            self.save_workspace(cx);
        } else {
            self.warn_banner("Sessions can only be reordered inside their own workspace");
        }
    }

    /// The cwd shown for the session on screen: what pi reported, or unknown.
    pub(super) fn session_workdir(&self) -> String {
        match &self.session_cwd {
            Some(cwd) if !cwd.is_empty() => cwd.clone(),
            _ => "unknown".to_string(),
        }
    }

    /// Switch to a session from the index: pi opens it, and the cwd comes from
    /// the file's own header (never assumed to be the launch directory).
    pub(super) fn open_session(
        &mut self,
        session: crate::session_index::IndexedSession,
        cx: &mut Context<Self>,
    ) {
        self.session_cwd = session.cwd.clone();
        self.switch_session_to(&session.path.display().to_string(), cx);
    }

    /// Switch to a session file from the index, keeping its recorded cwd.
    pub(super) fn open_session_path(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some(session) = self
            .sessions
            .iter()
            .find(|session| session.path.display().to_string() == path)
            .cloned()
        {
            self.open_session(session, cx);
        } else {
            self.switch_session_to(path, cx);
        }
    }

    /// Start pi in another directory. pi sees it as `current_dir`, so the
    /// session store, the project config and the trust lookup all follow.
    pub(super) fn restart_in(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let path = path.trim().to_string();
        if path.is_empty() {
            return;
        }
        let cwd = PathBuf::from(&path);
        if !cwd.is_dir() {
            self.warn_banner(format!("Not a directory: {path}"));
            return;
        }
        let options = self.client.launch().clone().with_cwd(path.clone());
        match PiClient::spawn_with(options) {
            Ok((client, events)) => {
                self.client = client.clone();
                cx.set_global(ClientGlobal(client));
                self.cwd = path;
                self.session_cwd = None;
                self.disconnected = false;
                self.banner = None;
                self.sessions.clear();
                self.session_requests.clear();
                self.queue_snapshots.clear();
                self.session_switch.finish();
                self.stop.finish();
                self.steering_request.reset();
                self.follow_up_request.reset();
                self.rename_request.reset();
                self.attach_events(events, window, cx);
                self.load_facts(cx);
                self.mention_files.clear();
                self.load_mention_files(cx);
                self.refresh(cx);
                self.say(format!("pi now runs in {}", self.cwd));
            }
            Err(error) => self.fail_banner(format!(
                "Could not start pi in {path} ({}): {error}",
                self.client.program()
            )),
        }
        cx.notify();
    }
}
