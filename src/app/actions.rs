//! User intent: `UiAction` dispatch, prompt/bash submission and banner state.
//! Every agent action below is one of pi's RPC commands; the client keeps no
//! agent state of its own.

use super::*;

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
                | UiAction::CycleThinking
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
            UiAction::NewSessionFrom => self.open_new_session_dialog(window, cx),
            UiAction::Stop => self.stop_run(cx),
            UiAction::Reconnect => self.reconnect(window, cx),
            UiAction::Stats => self.open_stats_dialog(window, cx),
            UiAction::About => self.open_about_dialog(window, cx),
            UiAction::InstallBridge => self.install_bridge(cx),
            UiAction::RemoveBridge => self.remove_bridge(cx),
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
            UiAction::CycleThinking => {
                client.request("cycle_thinking_level", json!({}));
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
            UiAction::TabTree => self.inspector_tab = InspectorTab::Tree,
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
        if let Some(command) = text.strip_prefix('!') {
            let command = command.trim().to_string();
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
            if !command.is_empty() {
                self.run_bash(command, false, cx);
            }
            return;
        }

        // pi rejects a prompt for as long as a compaction runs, so hold the text
        // and replay it from `compaction_end` instead of losing it to an error
        // banner. Extension commands are the exception: pi runs those before
        // that guard, so they go out immediately.
        if self.status.compacting && !self.is_extension_command(&text) {
            let images = std::mem::take(&mut self.pending_images);
            self.held.push(text, images, submit == Submit::FollowUp);
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.say("Queued until compaction ends");
            cx.notify();
            return;
        }
        let images = std::mem::take(&mut self.pending_images);
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.send_prompt(submit, text, images, cx);
        cx.notify();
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

    // ------------------------------------------------------------ bridge data

    /// True when the running pi process loaded the bridge extension. Everything
    /// below is gated on this, so a pi without the extension degrades to "not
    /// reported by the protocol" instead of showing invented values.
    pub(super) fn bridge_available(&self) -> bool {
        self.commands
            .iter()
            .any(|command| command.name == "pi-gpui:sessions")
    }

    fn has_bridge_command(&self, name: &str) -> bool {
        self.commands.iter().any(|command| command.name == name)
    }

    /// Ask the bridge for the session store and the environment facts. Both are
    /// read-only extension commands: pi answers them without starting a turn,
    /// and the payload arrives as a `notify` (see `transport`).
    pub(super) fn request_bridge(&mut self, cx: &mut Context<Self>) {
        if !self.client.is_alive() || self.status.streaming || self.status.compacting {
            return;
        }
        let client = rpc::client(cx);
        if self.has_bridge_command("pi-gpui:sessions") {
            client.request("prompt", json!({ "message": "/pi-gpui:sessions" }));
        }
        if self.has_bridge_command("pi-gpui:env") {
            client.request("prompt", json!({ "message": "/pi-gpui:env" }));
        }
    }

    /// Just the session store, e.g. after a switch named the current session.
    pub(super) fn request_sessions(&mut self, cx: &mut Context<Self>) {
        if !self.client.is_alive() || self.status.streaming || self.status.compacting {
            return;
        }
        if self.has_bridge_command("pi-gpui:sessions") {
            rpc::client(cx).request("prompt", json!({ "message": "/pi-gpui:sessions" }));
        }
    }

    /// Apply one decoded bridge message.
    pub(super) fn apply_bridge_payload(&mut self, payload: model::Payload, cx: &mut Context<Self>) {
        // pi runs a session in the directory the session carries, which can
        // differ from the launch directory. Follow it so the next launch and
        // the sidebar labels describe the session on screen.
        let cwd = payload.cwd().to_string();
        if !cwd.is_empty() {
            self.cwd = cwd;
        }
        match payload {
            model::Payload::Sessions {
                sessions, error, ..
            } => {
                self.sessions = sessions;
                self.sessions_error = error;
            }
            model::Payload::Env(env) => {
                if !env.error.is_empty() {
                    self.sessions_error = env.error.clone();
                }
                self.env = Some(env);
            }
        }
        self.bridge_global = crate::bridge::is_global_installed();
        cx.notify();
    }

    /// Collect the few facts only the pi CLI reports. Runs on a worker thread:
    /// each probe is a separate process, which must never block the UI.
    pub(super) fn probe_cli(&mut self, cx: &mut Context<Self>) {
        if self.cli_probing || !self.client.is_alive() {
            return;
        }
        self.cli_probing = true;
        let program = self.client.program().to_string();
        let cwd = self.cwd.clone();
        let mut providers: Vec<String> = self.models.iter().map(|m| m.provider.clone()).collect();
        providers.sort();
        providers.dedup();
        let receiver = crate::cli::collect_async(program, cwd, providers);
        cx.spawn(async move |this, cx| {
            let facts = receiver.await.unwrap_or_default();
            let _ = this.update(cx, |app, cx| app.apply_cli_facts(facts, cx));
        })
        .detach();
    }

    pub(super) fn apply_cli_facts(&mut self, facts: model::CliFacts, cx: &mut Context<Self>) {
        self.cli = facts;
        self.cli_probing = false;
        cx.notify();
    }

    /// Copy the bridge into pi's global extensions directory. Opt-in: from then
    /// on our code also runs in the user's terminal pi sessions.
    pub(super) fn install_bridge(&mut self, cx: &mut Context<Self>) {
        match crate::bridge::install_global() {
            Ok(path) => {
                self.bridge_global = true;
                self.say(format!(
                    "Bridge installed at {}; it takes effect the next time pi starts",
                    path.display()
                ));
            }
            Err(error) => self.fail_banner(format!("Could not install the bridge: {error}")),
        }
        cx.notify();
    }

    pub(super) fn remove_bridge(&mut self, cx: &mut Context<Self>) {
        match crate::bridge::remove_global() {
            Ok(true) => {
                self.bridge_global = false;
                self.say("Removed the bridge from pi's extensions directory");
            }
            Ok(false) => {
                self.bridge_global = false;
                self.warn_banner("No bridge file was installed in pi's extensions directory");
            }
            Err(error) => self.fail_banner(format!("Could not remove the bridge: {error}")),
        }
        cx.notify();
    }

    /// Session rows the sidebar shows: the store order (newest first, as the
    /// bridge sorted it) narrowed by the filter box.
    pub(super) fn visible_sessions(&self, cx: &Context<Self>) -> Vec<model::SessionEntry> {
        let needle = self.session_filter.read(cx).value().trim().to_lowercase();
        self.sessions
            .iter()
            .filter(|session| {
                needle.is_empty()
                    || session.label().to_lowercase().contains(&needle)
                    || session.cwd.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect()
    }
}
