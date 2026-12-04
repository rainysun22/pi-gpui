//! Protocol policy that needs no window: what a `prompt` response means for the
//! optimistic "a turn is running" state, and which extension-UI requests are
//! still answerable.
//!
//! pi answers `prompt` only after its preflight step and reports the outcome as
//! `data.disposition`:
//!
//! * `started`  – a run was really started (`agent_start` follows),
//! * `queued`   – the message was queued behind a running turn,
//! * `handled`  – an extension command or input handler consumed the text, so no
//!   turn exists at all.
//!
//! Bare success (no disposition) and bare failure also happen, which is why the
//! rollback decision lives here instead of in the view.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Started,
    Queued,
    Handled,
    Unknown,
}

impl Disposition {
    pub fn parse(value: &str) -> Self {
        match value {
            "started" => Self::Started,
            "queued" => Self::Queued,
            "handled" => Self::Handled,
            _ => Self::Unknown,
        }
    }
}

/// What the footer should say after a response.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    /// Keep whatever the running turn is already reporting.
    #[default]
    Unchanged,
    Set(&'static str),
    Clear,
}

/// The part of the view a prompt response may change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PromptTick {
    /// Replacement for `Status::streaming`; `None` leaves it untouched.
    pub streaming: Option<bool>,
    pub activity: Activity,
    /// Reload the transcript, because pi changed it without a run.
    pub refresh: bool,
}

impl PromptTick {
    /// `was_streaming` is the value the view had before it submitted.
    pub fn from_response(disposition: Disposition, was_streaming: bool) -> Self {
        match disposition {
            // A real run started: keep the optimistic state, it is now true.
            Disposition::Started => Self {
                streaming: Some(true),
                activity: Activity::Set("Thinking"),
                refresh: false,
            },
            // Queued behind the running turn: the turn's own activity text is
            // the truthful one, so do not overwrite it.
            Disposition::Queued => Self {
                streaming: Some(true),
                activity: Activity::Unchanged,
                refresh: false,
            },
            // Consumed by an extension command or input handler: no turn ran.
            Disposition::Handled => Self {
                streaming: Some(was_streaming),
                activity: if was_streaming {
                    Activity::Unchanged
                } else {
                    // No turn exists, so nothing may keep claiming to work.
                    Activity::Clear
                },
                refresh: true,
            },
            // pi answered without telling us; trust the events that followed.
            Disposition::Unknown => Self {
                streaming: None,
                activity: Activity::Unchanged,
                refresh: true,
            },
        }
    }

    /// A `prompt` that failed, or a run that ended without a response.
    pub fn without_turn(failed: bool, was_streaming: bool) -> Self {
        if failed {
            Self {
                streaming: Some(was_streaming),
                activity: Activity::Unchanged,
                refresh: false,
            }
        } else {
            Self {
                streaming: Some(false),
                activity: Activity::Clear,
                refresh: true,
            }
        }
    }
}

/// Live extension-UI dialogs, keyed by the id pi generated for the request.
///
/// pi resolves a timed-out dialog on its own and forgets the id, so an answer
/// that arrives afterwards is ignored by pi — but sending it is still wrong for
/// the user, who no longer has a dialog to justify it. Tracking liveness makes
/// "who answers first wins" explicit: submit, cancel and timeout all go through
/// the same removal.
#[derive(Debug, Default)]
pub struct ExtRequestTable {
    live: HashMap<String, String>,
}

impl ExtRequestTable {
    pub fn track(&mut self, id: impl Into<String>, method: impl Into<String>) {
        self.live.insert(id.into(), method.into());
    }

    /// Claim the request. `Some(method)` means the caller may answer it.
    pub fn resolve(&mut self, id: &str) -> Option<String> {
        self.live.remove(id)
    }

    /// Same as [`resolve`](Self::resolve), named for the timer path.
    pub fn expire(&mut self, id: &str) -> Option<String> {
        self.live.remove(id)
    }
}

/// Join texts that never ran, so `Esc` puts queued input back in the editor.
///
/// Existing editor content is kept first; each queued message becomes its own
/// paragraph.
pub fn merge_queued_text(existing: &str, queued: &[String]) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let existing = existing.trim_end();
    if !existing.is_empty() {
        parts.push(existing);
    }
    for text in queued {
        let text = text.trim();
        if !text.is_empty() {
            parts.push(text);
        }
    }
    parts.join("\n\n")
}

/// A prompt submitted while pi was compacting, waiting to be replayed.
///
/// pi refuses a `prompt` for as long as a compaction is running
/// (`Cannot submit a prompt while compaction is in progress`, agent-session.js),
/// so the client holds the text and its images and replays them after
/// `compaction_end` — the same thing the TUI does with its
/// `compactionQueuedMessages` list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldPrompt {
    pub text: String,
    pub images: Vec<(String, String, String)>,
    /// Submitted with `Submit::FollowUp`, so it queues instead of steering.
    pub follow_up: bool,
}

/// Prompts waiting for the compaction in progress to finish, in submit order.
#[derive(Debug, Default)]
pub struct HeldQueue {
    items: Vec<HeldPrompt>,
}

impl HeldQueue {
    pub fn push(
        &mut self,
        text: impl Into<String>,
        images: Vec<(String, String, String)>,
        follow_up: bool,
    ) {
        self.items.push(HeldPrompt {
            text: text.into(),
            images,
            follow_up,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn items(&self) -> &[HeldPrompt] {
        &self.items
    }

    /// Take every held prompt out; the caller replays them in this order.
    pub fn drain(&mut self) -> Vec<HeldPrompt> {
        std::mem::take(&mut self.items)
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// The command a composer line addresses, when it opens with `/`.
///
/// pi runs extension commands on `/name` before it looks at compaction, so those
/// must be sent instead of held; everything else has to wait. Unlike `prompt`,
/// `follow_up` refuses commands outright, so nothing but `prompt` can carry one.
pub fn slash_command(text: &str) -> Option<&str> {
    let rest = text.trim_start().strip_prefix('/')?;
    let name = rest.split_whitespace().next().unwrap_or("");
    (!name.is_empty()).then_some(name)
}

/// Whether an appended session entry can change the session tree, i.e. whether
/// it is structural rather than a plain message. Keeps `entry_appended` from
/// triggering a full `get_tree` for every message.
pub fn entry_changes_tree(kind: &str) -> bool {
    !matches!(kind, "message" | "")
}

/// Texts a `clear_queue` response and the local mirror together know about,
/// in pi's order, without duplicates.
///
/// The response is authoritative — pi empties its queue before answering — but
/// a build that sends no `data` still leaves the mirror, so both are merged.
pub fn queued_texts(
    from_response: impl IntoIterator<Item = String>,
    from_mirror: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let mut texts: Vec<String> = Vec::new();
    for text in from_response.into_iter().chain(from_mirror) {
        if !text.trim().is_empty() && !texts.contains(&text) {
            texts.push(text);
        }
    }
    texts
}

/// Banner text for responses that arrived after this client stopped waiting.
/// Repeated arrivals are counted rather than replacing each other.
pub fn late_response_note(count: usize, latest: &str) -> String {
    if count <= 1 {
        format!("Ignored a response pi-gpui is no longer waiting for ({latest})")
    } else {
        format!("Ignored {count} responses pi-gpui is no longer waiting for (latest: {latest})")
    }
}

/// Event kinds that describe the transcript or run of the session on screen.
/// While a switch is in flight they still belong to the session being left, so
/// applying them would mix two sessions or clear the new session's run flag.
/// Runtime-wide events (extension dialogs, bash output, errors) are not listed:
/// they apply regardless of which session is current.
pub fn session_scoped_event(kind: &str) -> bool {
    matches!(
        kind,
        "message_start"
            | "message_update"
            | "message_end"
            | "turn_start"
            | "turn_end"
            | "agent_start"
            | "agent_end"
            | "agent_settled"
            | "tool_execution_start"
            | "tool_execution_update"
            | "tool_execution_end"
            | "entry_appended"
            | "compaction_start"
            | "compaction_end"
            | "auto_compaction_start"
            | "auto_compaction_end"
            | "auto_retry_start"
            | "auto_retry_end"
            | "summarization_retry_scheduled"
            | "summarization_retry_attempt_start"
            | "summarization_retry_finished"
            | "session_info_changed"
            | "thinking_level_changed"
            | "queue_update"
    )
}

/// Whether an event must be dropped because a switch is in flight and the
/// event describes the session being left.
pub fn drop_session_event(switching: bool, kind: &str) -> bool {
    switching && session_scoped_event(kind)
}

/// The session generation a view is showing.
///
/// Every switch bumps the generation when it starts. Session-scoped requests
/// record the generation they were sent at, so an answer that arrives after a
/// switch started can be recognised as stale instead of overwriting the new
/// session's rows, tree, or status.
#[derive(Debug, Default)]
pub struct SessionSwitch {
    switching: bool,
    generation: u64,
}

impl SessionSwitch {
    /// Start a switch. Later requests get a new generation, so answers to
    /// requests for the session on screen are stale from here on.
    pub fn begin(&mut self) {
        self.switching = true;
        self.generation += 1;
    }

    /// The switch was applied, refused, failed, or cancelled. Either way the
    /// view is no longer switching; a refused switch leaves the old session
    /// current, so nothing on screen has to change.
    pub fn finish(&mut self) {
        self.switching = false;
    }

    pub fn is_switching(&self) -> bool {
        self.switching
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether an answer requested at `issued` still describes the session on
    /// screen.
    pub fn accepts(&self, issued: u64) -> bool {
        issued == self.generation
    }
}

/// The newest request a UI control is waiting on.
///
/// pi's `set_steering_mode`, `set_follow_up_mode` and `set_session_name` answers
/// carry no payload, so the control's value only changes once `get_state`
/// reports it. One request may be in flight per control: issuing another
/// supersedes the older one, whose answer still arrives but describes an
/// intent that is no longer the newest.
#[derive(Debug, Default)]
pub struct Latest {
    id: Option<String>,
}

impl Latest {
    /// Register a just-sent request as the one whose answer wins.
    pub fn issue(&mut self, id: &str) {
        self.id = Some(id.to_string());
    }

    /// Whether `id` is still the newest request.
    pub fn is_current(&self, id: &str) -> bool {
        self.id.as_deref() == Some(id)
    }

    /// A request is still waiting for its answer; the control stays busy.
    pub fn pending(&self) -> bool {
        self.id.is_some()
    }

    /// The answer for `id` arrived. Returns whether it was the newest request;
    /// an answer to a superseded request changes nothing.
    pub fn settle(&mut self, id: &str) -> bool {
        if !self.is_current(id) {
            return false;
        }
        self.id = None;
        true
    }

    /// The transport died, so nothing can answer any more.
    pub fn reset(&mut self) {
        self.id = None;
    }
}

/// What to do with queued input after `clear_queue` answered.
#[derive(Debug, PartialEq, Eq)]
pub enum QueueRestore {
    /// The editor still held exactly what the user had when the queue was
    /// cleared, so the queued text is appended to it.
    Restored(String),
    /// The user edited the editor since then; their draft wins.
    KeptDraft,
}

/// Decide whether queued input may be written back into the editor.
///
/// `snapshot` is the editor content captured when `clear_queue` was sent.
/// Only an untouched editor is refilled: typing or deleting since then means
/// the draft wins, and the caller reports the queued text instead of merging
/// it into (and possibly overwriting) the user's edit.
pub fn restore_queued_text(snapshot: &str, current: &str, queued: &[String]) -> QueueRestore {
    if snapshot != current {
        return QueueRestore::KeptDraft;
    }
    QueueRestore::Restored(merge_queued_text(current, queued))
}

/// Phase of one stop request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StopPhase {
    #[default]
    Idle,
    /// `clear_queue` is out; abort waits for its answer.
    Clearing,
    /// The queue is empty (or its clear failed); `abort` is out.
    Aborting,
}

/// One stop request, run strictly as `clear_queue` → `abort`.
///
/// pi starts a queued turn as soon as the current one ends, so aborting while
/// the queue is still full can run the leftover text. The flow therefore waits
/// for the queue clear's own answer before sending abort, and only one stop is
/// allowed at a time so repeated Esc/Stop presses cannot duplicate commands.
#[derive(Debug, Default)]
pub struct StopFlow {
    phase: StopPhase,
    clear_id: Option<String>,
}

impl StopFlow {
    /// Claim a stop for the `clear_queue` request `clear_id`. `false` while a
    /// stop is already in flight.
    pub fn begin(&mut self, clear_id: impl Into<String>) -> bool {
        if self.phase != StopPhase::Idle {
            return false;
        }
        self.phase = StopPhase::Clearing;
        self.clear_id = Some(clear_id.into());
        true
    }

    /// Feed a `clear_queue` answer. `true` when it belongs to this stop, so the
    /// caller must send `abort` now — on success and on failure alike, because
    /// a leftover queue would otherwise start as soon as the turn ends.
    pub fn queue_cleared(&mut self, response_id: &str) -> bool {
        if self.phase != StopPhase::Clearing {
            return false;
        }
        let mine = self.clear_id.as_deref() == Some(response_id)
            // Older pi builds answer without echoing the request id; only one
            // stop is ever in flight, so an anonymous clear is still ours.
            || response_id.is_empty();
        if !mine {
            return false;
        }
        self.phase = StopPhase::Aborting;
        true
    }

    /// The abort finished (or the run ended); the stop is over.
    pub fn finish(&mut self) {
        self.phase = StopPhase::Idle;
        self.clear_id = None;
    }

    pub fn is_active(&self) -> bool {
        self.phase != StopPhase::Idle
    }
}

/// Banner text for a session-scoped answer dropped because a switch started
/// after it went out. Repeated arrivals are counted, like late responses.
pub fn stale_session_response_note(count: usize, command: &str) -> String {
    if count <= 1 {
        format!("Ignored a `{command}` answer from the session pi-gpui was leaving")
    } else {
        format!(
            "Ignored {count} answers from the session pi-gpui was leaving (latest: `{command}`)"
        )
    }
}
