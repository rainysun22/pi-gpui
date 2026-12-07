//! RPC plumbing for the view: event pump, response/event routing and the
//! extension-UI negotiator. No rendering happens here.

use super::platform::read_clipboard_png;
use super::util::*;
use super::*;
use std::time::Duration;

/// What a `prompt` command still owes the view if its answer goes wrong.
pub(super) struct PromptRollback {
    pub(super) text: String,
    pub(super) images: Vec<(String, String, String)>,
    /// The streaming flag the view had before it submitted.
    pub(super) was_streaming: bool,
}

impl PiApp {
    // ------------------------------------------------------------ transport

    /// Undo the optimistic turn state of a `prompt` that never started a turn,
    /// putting the text and images back where the user left them.
    pub(super) fn restore_prompt(
        &mut self,
        rollback: PromptRollback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.status.streaming = rollback.was_streaming;
        if !rollback.was_streaming {
            self.activity.clear();
        }
        if !rollback.text.is_empty() {
            let current = self.composer.read(cx).value().to_string();
            let text = model::merge_queued_text(&current, &[rollback.text]);
            self.composer
                .update(cx, |state, cx| state.set_value(text, window, cx));
        }
        if self.pending_images.is_empty() && !rollback.images.is_empty() {
            self.pending_images = rollback.images;
        }
    }

    /// Apply the state change a prompt response implies.
    pub(super) fn apply_prompt_tick(&mut self, tick: model::PromptTick, cx: &mut Context<Self>) {
        if let Some(streaming) = tick.streaming {
            self.status.streaming = streaming;
        }
        match tick.activity {
            model::Activity::Unchanged => {}
            model::Activity::Set(text) => self.activity = text.to_string(),
            model::Activity::Clear => self.activity.clear(),
        }
        if tick.refresh {
            let client = rpc::client(cx);
            client.request("get_messages", json!({}));
            client.request("get_session_stats", json!({}));
        }
    }

    /// Pump a client's event stream into this view until it closes.
    pub(super) fn attach_events(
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

    pub(super) fn reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.client.launch().clone().with_cwd(self.cwd.clone());
        match PiClient::spawn_with(options) {
            Ok((client, events)) => {
                self.client = client.clone();
                cx.set_global(ClientGlobal(client));
                self.disconnected = false;
                self.banner = None;
                // The new process starts its request ids from 1 again, so old
                // ids must not be matched against the new client's answers.
                self.session_requests.clear();
                self.queue_snapshots.clear();
                self.session_switch.finish();
                self.stop.finish();
                self.steering_request.reset();
                self.follow_up_request.reset();
                self.rename_request.reset();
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

    /// Escape: dismiss the top overlay, else stop the run (and drop anything
    /// queued), else clear the banner.
    pub(super) fn interrupt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Escape is bound in the app context, so a dialog never receives the
        // keystroke itself — without this branch Escape would abort the run
        // while a modal is covering the window.
        if window.has_active_dialog(cx) {
            if let Some(request) = self.open_ext_dialog.take() {
                self.cancel_extension_ui(&request, cx);
            }
            window.close_dialog(cx);
            cx.notify();
            return;
        }
        if self.status.streaming {
            // Same flow as the Stop button: clear_queue first, abort when it
            // is answered.
            self.stop_run(cx);
        } else if self.banner.is_some() {
            self.banner = None;
        }
        cx.notify();
    }

    /// Attach the clipboard image (Windows) as a pending attachment.
    pub(super) fn paste_image(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        // These answers describe the session on screen; each is tagged with the
        // current generation so a switch can discard it.
        for command in ["get_state", "get_messages", "get_session_stats", "get_tree"] {
            self.session_request(command, json!({}), cx);
        }
        let client = rpc::client(cx);
        client.request("get_available_models", json!({}));
        client.request("get_commands", json!({}));
        client.request("get_available_thinking_levels", json!({}));
    }

    /// One note per counted run of stale session answers; the first arrival
    /// warns, repeats raise the count instead of replacing the message.
    pub(super) fn note_stale_response(&mut self, command: &str, cx: &mut Context<Self>) {
        self.stale_responses += 1;
        let note = model::stale_session_response_note(self.stale_responses, command);
        self.warn_banner(note);
        cx.notify();
    }

    pub(super) fn handle_event(
        &mut self,
        event: ClientEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = window;
        match event {
            ClientEvent::Line(line) => {
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    self.protocol_warning(&line, cx);
                    return;
                };
                let kind = model::s(&value, "type");
                if model::drop_session_event(self.session_switch.is_switching(), &kind) {
                    // Still part of the session being left: applying it would
                    // mix transcripts, rows, or stream flags across sessions.
                    return;
                }
                match kind.as_str() {
                    "response" => self.handle_response(&value, window, cx),
                    "agent_start" => {
                        self.status.streaming = true;
                        self.banner = None;
                        self.activity = "Thinking".into();
                    }
                    "agent_settled" => {
                        self.status.streaming = false;
                        self.activity.clear();
                        // The run is over, so a pending stop has nothing left
                        // to abort.
                        self.stop.finish();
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
                        let attempt = model::u(&value, "attempt");
                        let max_attempts = model::u(&value, "maxAttempts");
                        self.summary_retry = Some((attempt, max_attempts));
                        let error = model::os(&value, "errorMessage").unwrap_or_default();
                        self.activity = if error.is_empty() {
                            format!("Summarization retry {attempt}/{max_attempts}")
                        } else {
                            format!("Summarization retry {attempt}/{max_attempts}: {error}")
                        };
                    }
                    "summarization_retry_attempt_start" => {
                        let (attempt, max_attempts) = self.summary_retry.unwrap_or((0, 0));
                        self.activity = model::summarization_retry_note(
                            &model::s(&value, "source"),
                            &model::s(&value, "reason"),
                            attempt,
                            max_attempts,
                        );
                    }
                    "summarization_retry_finished" => {
                        self.activity.clear();
                        self.summary_retry = None;
                    }
                    "extension_error" => {
                        self.fail_banner(format!(
                            "Extension error ({}): {}",
                            model::s(&value, "extensionPath"),
                            model::s(&value, "error")
                        ));
                    }
                    "extension_ui_request" => self.handle_extension_ui(&value, window, cx),
                    "entry_appended" => self.append_entry(&value, cx),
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
                // The process is gone: nothing can answer these any more.
                self.session_requests.clear();
                self.queue_snapshots.clear();
                self.session_switch.finish();
                self.stop.finish();
                self.steering_request.reset();
                self.follow_up_request.reset();
                self.rename_request.reset();
                let never_connected = self.status.session_id.is_empty();
                let program = self.client.program();
                // A bad --session/--continue also exits here, so name the flags
                // pi was launched with instead of blaming the CLI path alone.
                let flags = self.client.launch().args().join(" ");
                self.fail_banner(match (code, never_connected) {
                    (Some(code), true) => format!(
                        "pi exited with code {code} before connecting — check the pi CLI path ({program}) and its flags ({flags})"
                    ),
                    (Some(code), false) => {
                        format!("pi exited with code {code} — press Reconnect to restart it")
                    }
                    (None, true) => format!(
                        "pi exited before connecting — check the pi CLI path ({program}) and its flags ({flags})"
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
                self.session_requests.clear();
                self.queue_snapshots.clear();
                self.session_switch.finish();
                self.stop.finish();
                self.steering_request.reset();
                self.follow_up_request.reset();
                self.rename_request.reset();
                self.fail_banner(message);
                cx.notify();
            }
        }
    }

    /// An unparsable line is worth one warning, not one per frame.
    pub(super) fn protocol_warning(&mut self, line: &str, cx: &mut Context<Self>) {
        let preview = truncate(line.trim(), 120);
        if self.last_bad_line.as_deref() == Some(preview.as_str()) {
            return;
        }
        self.last_bad_line = Some(preview.clone());
        self.warn_banner(format!("pi sent a line that is not JSON: {preview}"));
        cx.notify();
    }

    /// Drive the compaction indicator from either event spelling.
    pub(super) fn handle_compaction(&mut self, value: &Value, cx: &mut Context<Self>) {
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
        // Compaction is over: replay whatever the user typed while it ran.
        self.flush_held(cx);
        cx.notify();
    }

    /// What a `prompt` command still owes the view if its answer goes wrong:
    /// the text, the attachments, and the streaming flag to restore.
    pub(super) fn handle_prompt_response(
        &mut self,
        data: &Value,
        rollback: Option<PromptRollback>,
        cx: &mut Context<Self>,
    ) {
        let disposition = model::Disposition::parse(&model::s(data, "disposition"));
        let was_streaming = rollback
            .as_ref()
            .map(|rollback| rollback.was_streaming)
            .unwrap_or(self.status.streaming);
        let tick = model::PromptTick::from_response(disposition, was_streaming);
        self.apply_prompt_tick(tick, cx);
        if disposition == model::Disposition::Unknown {
            // pi answered without a disposition: keep whatever the events said.
            self.warn_banner(
                "pi answered the prompt without a disposition — keeping the current state",
            );
            cx.notify();
        }
    }

    /// One note per distinct late/duplicated response. Repeats of the same id
    /// are dropped, and further ids are counted instead of overwriting each
    /// other in the single banner slot.
    pub(super) fn note_late_response(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.last_late_response.as_deref() == Some(id) {
            return;
        }
        self.late_responses += 1;
        self.last_late_response = Some(id.to_string());
        let note = model::late_response_note(self.late_responses, id);
        self.warn_banner(note);
        cx.notify();
    }

    /// Track a session-log entry as pi appends it, without a full reload.
    pub(super) fn append_entry(&mut self, value: &Value, cx: &mut Context<Self>) {
        let Some(entry) = value.get("entry") else {
            return;
        };
        let row = entry_row(entry);
        if row.id.is_empty() {
            return;
        }
        let structural = model::entry_changes_tree(&row.kind);
        model::upsert_entry(&mut self.entries, row);
        // The appended row is now the newest id we hold, so the next
        // incremental query resumes right after it.
        self.entries_cursor = model::entries_cursor(&self.entries);
        if structural {
            rpc::client(cx).request("get_tree", json!({}));
        }
        cx.notify();
    }

    /// Ask pi for the session log. `full` reloads from the start of the
    /// session; otherwise the newest id we hold is the `since` cursor, and the
    /// answer is merged into the rows already shown.
    pub(super) fn load_entries(&mut self, full: bool, cx: &mut Context<Self>) {
        let session = self.status.session_file.clone();
        if self.entries_session != session {
            // Rows and cursor belong to the session we just left.
            self.entries.clear();
            self.entries_cursor = None;
            self.entries_session = session;
        }
        let since = if full {
            None
        } else {
            self.entries_cursor.clone()
        };
        let mut params = json!({});
        if let Some(cursor) = &since {
            params["since"] = json!(cursor);
        }
        self.entries_since = since;
        self.session_request("get_entries", params, cx);
    }

    pub(super) fn sync_scroller(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn handle_response(
        &mut self,
        value: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let response_id = model::s(value, "id");
        // A response only counts while its id is still tracked here; anything
        // else is late, duplicated, or from a request that already timed out.
        let command = if response_id.is_empty() {
            model::s(value, "command")
        } else {
            match rpc::client(cx).take_issued(&response_id) {
                Some(command) => command,
                None => {
                    self.note_late_response(&response_id, cx);
                    return;
                }
            }
        };
        let rollback = self.pending.remove(&response_id);
        if let Some(issued) = self.session_requests.remove(&response_id)
            && !self.session_switch.accepts(issued)
        {
            // The answer describes the session that was on screen before the
            // switch started; applying it would overwrite the newer rows,
            // tree, or status.
            if command == "get_entries" {
                // The `since` cursor also belongs to the old session.
                self.entries_since = None;
            }
            self.note_stale_response(&command, cx);
            return;
        }
        if matches!(
            command.as_str(),
            "new_session" | "switch_session" | "fork" | "clone"
        ) {
            // Applied, refused, or cancelled: the view is no longer switching.
            // A refusal leaves the current session current, and since `begin`
            // no longer clears the rows/tree, nothing on screen is stale.
            self.session_switch.finish();
            if self.activity == "Switching session…" {
                self.activity.clear();
            }
        }
        if !model::b(value, "success") {
            let error = model::s(value, "error");
            let mut message = if error.is_empty() {
                format!("`{command}` failed")
            } else {
                error
            };
            let was_streaming = self.status.streaming;
            if command == "get_entries" {
                // Keep the rows already on screen; drop the cursor so the next
                // load asks for the whole session instead of a stale `since`.
                self.entries_since = None;
                self.entries_cursor = None;
            }
            if let Some(rollback) = rollback {
                if !rollback.text.is_empty() {
                    message = format!("{message} — the message is back in the editor");
                }
                self.restore_prompt(rollback, window, cx);
            } else if command == "prompt" {
                let tick = model::PromptTick::without_turn(true, was_streaming);
                self.apply_prompt_tick(tick, cx);
            }
            if command == "abort" {
                // Nothing is left to abort, whatever the reason.
                self.stop.finish();
            }
            if command == "clear_queue" {
                self.queue_snapshots.remove(&response_id);
                if self.stop.queue_cleared(&response_id) {
                    // A failed clear still aborts: a leftover queue would run
                    // as soon as the current turn ends.
                    rpc::client(cx).request("abort", json!({}));
                }
            }
            if matches!(
                command.as_str(),
                "new_session" | "switch_session" | "fork" | "clone"
            ) {
                // Events from the old session were ignored while switching, so
                // a refused switch has to resync whatever they would have said
                // (a run that ended, a renamed session).
                self.refresh(cx);
            }
            // A control whose newer request is already in flight must stay busy:
            // `settle` only answers the request it is still waiting for.
            self.rename_request.settle(&response_id);
            self.steering_request.settle(&response_id);
            self.follow_up_request.settle(&response_id);
            self.fail_banner(message);
            cx.notify();
            return;
        }
        let data = value.get("data").cloned().unwrap_or(Value::Null);
        match command.as_str() {
            "prompt" => self.handle_prompt_response(&data, rollback, cx),
            "get_state" => {
                self.status.apply(&data);
                // Startup and pi-driven switches both land here: load the log
                // of the session now on screen so the trajectory is not empty
                // until the first `entry_appended`.
                if self.entries_session != self.status.session_file {
                    self.load_entries(true, cx);
                }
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
                // A missed `compaction_end` must not strand held prompts.
                self.flush_held(cx);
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
                // Command names come from pi; the files it keeps are read
                // separately (see `load_facts`) and never over the protocol.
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
                // Nothing queued may be dropped: put it back in the editor,
                // but only over the draft the user had when the queue was
                // cleared. Text typed since then wins.
                //
                // The response is authoritative: pi empties its `queue_update`
                // before answering, so the local mirror is usually already
                // gone by the time this arrives. Keep any local text the
                // response does not mention (older pi builds send no data).
                let from_response = string_list(&data, "steering")
                    .into_iter()
                    .chain(string_list(&data, "followUp"));
                let from_mirror = self.steering.iter().chain(self.follow_up.iter()).cloned();
                let queued = model::queued_texts(from_response, from_mirror);
                let snapshot = self.queue_snapshots.remove(&response_id);
                if !queued.is_empty() {
                    match snapshot {
                        Some(snapshot) => {
                            let current = self.composer.read(cx).value().to_string();
                            match model::restore_queued_text(&snapshot, &current, &queued) {
                                model::QueueRestore::Restored(text) => {
                                    self.composer
                                        .update(cx, |state, cx| state.set_value(text, window, cx));
                                    self.say(format!(
                                        "Put {} queued message(s) back in the editor",
                                        queued.len()
                                    ));
                                }
                                model::QueueRestore::KeptDraft => {
                                    self.warn_banner(format!(
                                        "Kept {} queued message(s) out of the editor because it changed",
                                        queued.len()
                                    ));
                                }
                            }
                        }
                        None => {
                            // No snapshot means an unchanged editor cannot be
                            // proven; do not overwrite whatever is in there.
                            self.warn_banner(format!(
                                "Kept {} queued message(s) out of the editor because the draft was not recorded",
                                queued.len()
                            ));
                        }
                    }
                }
                self.steering.clear();
                self.follow_up.clear();
                self.status.pending = 0;
                // A stop waiting on this answer moves on to abort now.
                if self.stop.queue_cleared(&response_id) {
                    rpc::client(cx).request("abort", json!({}));
                }
            }
            "abort" => self.stop.finish(),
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
                    self.entries.clear();
                    self.entries_cursor = None;
                    self.entries_since = None;
                    self.entries_session.clear();
                    self.tree.clear();
                    // The queue and the run belong to the session we left.
                    self.steering.clear();
                    self.follow_up.clear();
                    self.status.pending = 0;
                    self.status.streaming = false;
                    self.stop.finish();
                    // The compaction note belongs to the session we just left.
                    self.compaction_note = None;
                    self.summary_retry = None;
                    self.sync_scroller(cx);
                    self.refresh(cx);
                    // A fresh session starts with its own entry log.
                    self.load_entries(true, cx);
                    // The session store now has a new "most recent" entry.
                    self.session_cwd = None;
                    self.refresh_sessions(cx);
                    self.activity.clear();
                    self.say("Session switched");
                    // A rename asked for on another session: pi has it open now,
                    // so the name can finally be applied.
                    if let Some(name) = self.pending_rename.take() {
                        let id =
                            rpc::client(cx).request("set_session_name", json!({ "name": name }));
                        self.rename_request.issue(&id);
                        self.activity = "Renaming the session…".to_string();
                    }
                } else {
                    // Cancelled: the old session is still current, and events
                    // were ignored while switching; resync what they missed.
                    self.refresh(cx);
                }
            }
            // The success payload carries no name, and pi answers no mode at all:
            // the effective value is only in `get_state`, so read it back instead
            // of trusting what was sent. An answer to a superseded request is
            // ignored so it cannot overwrite the newer one's result.
            "set_steering_mode" | "set_follow_up_mode" | "set_session_name" => {
                let current = if command == "set_steering_mode" {
                    self.steering_request.settle(&response_id)
                } else if command == "set_follow_up_mode" {
                    self.follow_up_request.settle(&response_id)
                } else {
                    self.rename_request.settle(&response_id)
                };
                if current {
                    self.session_request("get_state", json!({}), cx);
                }
            }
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
                let path = model::s(&data, "path");
                if path.is_empty() {
                    self.say("Transcript exported");
                } else {
                    self.last_export = Some(path.clone());
                    self.say(format!("Exported to {path}"));
                }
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
                // A failed incremental query keeps the rows we have; the
                // cursor is dropped so the next load is a full one.
                if let Some(entries) = data.get("entries").and_then(|e| e.as_array()) {
                    let rows: Vec<EntryRow> = entries.iter().map(entry_row).collect();
                    if let Some(cursor) = self.entries_since.take() {
                        let added = model::merge_entries(&mut self.entries, rows);
                        self.entries_cursor = model::entries_cursor(&self.entries);
                        self.say(if added == 0 {
                            format!("No new session entries since {}", short_id(&cursor))
                        } else {
                            format!(
                                "{added} new session entr{} since {}",
                                if added == 1 { "y" } else { "ies" },
                                short_id(&cursor)
                            )
                        });
                    } else {
                        self.entries = rows;
                        self.entries_cursor = model::entries_cursor(&self.entries);
                    }
                    self.entries_session = self.status.session_file.clone();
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

    pub(super) fn handle_extension_ui(
        &mut self,
        value: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let method = model::s(value, "method");
        let id = model::s(value, "id");
        if matches!(method.as_str(), "select" | "confirm" | "input" | "editor") {
            // Remember the request so an answer can be sent at most once, and
            // arm pi's own timeout: when it fires pi resolves the dialog with
            // the default value and forgets the id.
            self.ext_requests.track(id.clone(), method.clone());
            self.open_ext_dialog = Some(id.clone());
            let timeout = model::u(value, "timeout");
            if timeout > 0 {
                let timer_id = id.clone();
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(timeout))
                        .await;
                    let _ = this.update_in(cx, |app, window, cx| {
                        app.expire_extension_ui(&timer_id, window, cx);
                    });
                })
                .detach();
            }
        }
        match method.as_str() {
            "notify" => {
                // Prose only: this client never decodes protocol facts out of
                // a notify payload (settings and sessions are read from disk).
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
                let me = self.me.clone();
                window.open_dialog(cx, move |dialog, _window, _cx| {
                    let rows: Vec<Button> = options
                        .iter()
                        .map(|option| {
                            let chosen = option.clone();
                            let request_id = request_id.clone();
                            let me = me.clone();
                            Button::new(format!("ext-select-{}-{}", request_id, option))
                                .ghost()
                                .small()
                                .w_full()
                                .label(option.clone())
                                .on_click(move |_, window, cx| {
                                    let payload = json!({
                                        "type": "extension_ui_response",
                                        "id": request_id.clone(),
                                        "value": chosen,
                                    });
                                    let _ = me.update(cx, |app, cx| {
                                        app.respond_extension_ui(&request_id, payload, cx);
                                    });
                                    window.close_dialog(cx);
                                })
                        })
                        .collect();
                    dialog
                        .title(title.clone())
                        .w(px(480.))
                        .on_cancel({
                            let request_id = request_id.clone();
                            let me = me.clone();
                            move |_, _, cx| {
                                let _ = me.update(cx, |app, cx| {
                                    app.cancel_extension_ui(&request_id, cx);
                                });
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
                let me = self.me.clone();
                window.open_dialog(cx, move |dialog, _window, _cx| {
                    let request_id = request_id.clone();
                    let me = me.clone();
                    dialog
                        .title(title.clone())
                        .w(px(460.))
                        .on_cancel({
                            let request_id = request_id.clone();
                            let me = me.clone();
                            move |_, _, cx| {
                                let _ = me.update(cx, |app, cx| {
                                    app.cancel_extension_ui(&request_id, cx);
                                });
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
                                            .on_click({
                                                let me = me.clone();
                                                move |_, window, cx| {
                                                    let payload = json!({
                                                        "type": "extension_ui_response",
                                                        "id": request_id.clone(),
                                                        "confirmed": true,
                                                    });
                                                    let _ = me.update(cx, |app, cx| {
                                                        app.respond_extension_ui(
                                                            &request_id,
                                                            payload,
                                                            cx,
                                                        );
                                                    });
                                                    window.close_dialog(cx);
                                                }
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
                let me = self.me.clone();
                let first_focus = Cell::new(true);
                window.open_dialog(cx, move |dialog, window, cx| {
                    let field = input.clone();
                    let submit = input.clone();
                    let request_id = request_id.clone();
                    let me = me.clone();
                    if first_focus.replace(false) {
                        field.update(cx, |state, cx| state.focus(window, cx));
                    }
                    dialog
                        .title(title.clone())
                        .w(px(if is_editor { 620. } else { 480. }))
                        .on_cancel({
                            let request_id = request_id.clone();
                            let me = me.clone();
                            move |_, _, cx| {
                                let _ = me.update(cx, |app, cx| {
                                    app.cancel_extension_ui(&request_id, cx);
                                });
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
                                                let payload = json!({
                                                    "type": "extension_ui_response",
                                                    "id": request_id.clone(),
                                                    "value": value,
                                                });
                                                let _ = me.update(cx, |app, cx| {
                                                    app.respond_extension_ui(
                                                        &request_id,
                                                        payload,
                                                        cx,
                                                    );
                                                });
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
}
