//! User intent: `UiAction` dispatch, prompt/bash submission, banner state and
//! session list maintenance.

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
                self.begin_session_switch();
                client.request("new_session", json!({}));
            }
            UiAction::NewSessionFrom => self.open_new_session_dialog(window, cx),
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
                client.request("get_fork_messages", json!({}));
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
        let was_streaming = self.status.streaming;
        let rollback = PromptRollback {
            text: text.clone(),
            images: self.pending_images.clone(),
            was_streaming,
        };
        let id = rpc::client(cx).request("prompt", params);
        self.pending.insert(id, rollback);
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.pending_images.clear();
        // Optimistic, but every answer path rolls this back: `handled` by an
        // extension command, a failure, or a turn that just ended.
        self.status.streaming = true;
        self.activity = "Thinking".into();
        self.banner = None;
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

    pub(super) fn refresh_sessions(&mut self, cx: &mut Context<Self>) {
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

    /// Called before asking pi for another session, so events that still
    /// belong to the current one cannot leak into the next view.
    pub(super) fn begin_session_switch(&mut self) {
        self.switching = true;
        self.entries.clear();
        self.tree.clear();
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
}
