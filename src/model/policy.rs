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
