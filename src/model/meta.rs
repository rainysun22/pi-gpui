//! Session-level metadata: models, commands, entries, tree nodes, bash
//! records, statistics and status.

use super::*;

// ---------------------------------------------------------------- meta

#[derive(Clone, Debug, Default)]
pub(crate) struct ModelInfo {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub reasoning: bool,
    pub context_window: u64,
    pub cost_in: f64,
    pub cost_out: f64,
}

impl ModelInfo {
    pub fn from_value(v: &Value) -> Self {
        Self {
            id: s(v, "id"),
            name: s(v, "name"),
            provider: s(v, "provider"),
            reasoning: b(v, "reasoning"),
            context_window: u(v, "contextWindow"),
            cost_in: v.get("cost").map(|c| f(c, "input")).unwrap_or(0.0),
            cost_out: v.get("cost").map(|c| f(c, "output")).unwrap_or(0.0),
        }
    }

    pub fn display(&self) -> String {
        if self.name.is_empty() {
            self.id.clone()
        } else {
            self.name.clone()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CmdInfo {
    pub name: String,
    pub description: String,
    pub source: String,
    /// File a skill/prompt command came from, when pi reports one.
    pub path: String,
    /// `user`, `project`, `temporary` … as reported by pi's discovery.
    pub scope: String,
}

impl CmdInfo {
    pub fn from_value(v: &Value) -> Self {
        let info = v.get("sourceInfo").unwrap_or(&Value::Null);
        Self {
            name: s(v, "name"),
            description: s(v, "description"),
            source: s(v, "source"),
            path: s(info, "path"),
            scope: s(info, "scope"),
        }
    }

    pub fn is_skill(&self) -> bool {
        self.source == "skill"
    }

    /// `skill:gpui-kit` -> `gpui-kit`.
    pub fn skill_name(&self) -> String {
        self.name
            .strip_prefix("skill:")
            .unwrap_or(&self.name)
            .to_string()
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct EntryInfo {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub depth: usize,
}

/// One session-log entry as the tree view shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntryRow {
    pub id: String,
    pub kind: String,
    pub preview: String,
    /// `HH:MM:SS` of the entry's own timestamp; empty when pi sent none.
    pub clock: String,
    /// Message role (`user`, `assistant`, `toolResult`, …) or empty.
    pub role: String,
    /// Tool name for a tool result, empty otherwise.
    pub tool: String,
    /// Milliseconds of the entry's timestamp, `0` when pi sent none. Only used
    /// to place the entry on the track.
    pub stamp_ms: f64,
}

/// Buckets the session timeline into `slots` columns so every lane shares one
/// time axis. A slot is marked for the lane of each entry that lands in it;
/// entries pi sent without a timestamp fill the first slot.
pub(crate) fn track_slots(rows: &[EntryRow], slots: usize) -> Vec<[bool; 4]> {
    let slots = slots.max(1);
    let mut grid = vec![[false; 4]; slots];
    let (first, last) = rows
        .iter()
        .filter(|row| row.stamp_ms > 0.0)
        .fold((f64::MAX, f64::MIN), |(low, high), row| {
            (low.min(row.stamp_ms), high.max(row.stamp_ms))
        });
    let span = if last > first { last - first } else { 0.0 };
    for row in rows {
        let index = if span > 0.0 && row.stamp_ms > 0.0 {
            (((row.stamp_ms - first) / span) * (slots - 1) as f64).round() as usize
        } else {
            0
        };
        let lane = match row.lane() {
            Lane::Input => 0,
            Lane::Model => 1,
            Lane::Tool => 2,
            Lane::Other => 3,
        };
        grid[index.min(slots - 1)][lane] = true;
    }
    grid
}

/// Which lane of the track an entry belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Input,
    Model,
    Tool,
    Other,
}

impl Lane {
    pub fn label(self) -> &'static str {
        match self {
            Lane::Input => "Input",
            Lane::Model => "Model",
            Lane::Tool => "Tool",
            Lane::Other => "Other",
        }
    }
}

impl EntryRow {
    pub fn lane(&self) -> Lane {
        match self.role.as_str() {
            "user" => Lane::Input,
            "assistant" => Lane::Model,
            "toolResult" | "tool" | "toolUse" => Lane::Tool,
            _ if !self.tool.is_empty() => Lane::Tool,
            _ => Lane::Other,
        }
    }

    /// Text the tree view searches.
    pub fn haystack(&self) -> String {
        format!(
            "{} {} {} {}",
            self.clock, self.kind, self.tool, self.preview
        )
        .to_lowercase()
    }
}

/// `2026-12-03T14:05:00.000Z` -> `14:05:00`; anything else stays empty rather
/// than guessing a time pi did not send.
pub fn clock(iso: &str) -> String {
    match iso.get(11..19) {
        Some(time) if time.as_bytes().get(2) == Some(&b':') => time.to_string(),
        _ => String::new(),
    }
}

/// Keep the entry list in step with `entry_appended` without a reload.
///
/// Returns `true` when the row is new; an existing row is updated in place so
/// the list order stays the session's order.
pub fn upsert_entry(rows: &mut Vec<EntryRow>, row: EntryRow) -> bool {
    if let Some(existing) = rows.iter_mut().find(|existing| existing.id == row.id) {
        existing.kind = row.kind;
        existing.preview = row.preview;
        existing.clock = row.clock;
        existing.role = row.role;
        existing.tool = row.tool;
        return false;
    }
    rows.push(row);
    true
}

/// Where pi-gpui proposes to write an exported HTML transcript. pi itself
/// picks a timestamped name in its own directory; naming the file here keeps
/// the result next to the project the user is working on.
pub(crate) fn default_export_path(cwd: &str, session_id: &str) -> String {
    let stem = if session_id.is_empty() {
        "pi-session".to_string()
    } else {
        format!(
            "pi-session-{}",
            session_id.chars().take(8).collect::<String>()
        )
    };
    let dir = cwd.trim_end_matches(['/', '\\']);
    if dir.is_empty() {
        return format!("{stem}.html");
    }
    // Keep the separator the working directory already uses, so the dialog
    // shows a consistent path instead of a mixed one.
    let sep = if dir.contains('\\') && !dir.contains('/') {
        '\\'
    } else {
        '/'
    };
    format!("{dir}{sep}{stem}.html")
}

/// Why `path` cannot be used for an export, if anything is obviously wrong
/// with it. pi answers `success:false` for real write errors; catching the
/// mistakes we can see keeps the dialog open instead of spending a round-trip
/// and losing the typed path.
pub(crate) fn export_path_problem(path: &str) -> Option<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Some("Choose a file to export to".to_string());
    }
    if trimmed.ends_with('/') || trimmed.ends_with('\\') {
        return Some(format!("`{trimmed}` is a folder — add a file name"));
    }
    match std::path::Path::new(trimmed).parent() {
        Some(dir) if !dir.as_os_str().is_empty() && !dir.is_dir() => {
            Some(format!("`{}` does not exist", dir.display()))
        }
        _ => None,
    }
}

/// Merge an incremental `get_entries` answer into the rows already on screen:
/// unknown ids append in pi's order, known ids are refreshed in place.
pub(crate) fn merge_entries(rows: &mut Vec<EntryRow>, incoming: Vec<EntryRow>) -> usize {
    let mut added = 0;
    for row in incoming {
        if upsert_entry(rows, row) {
            added += 1;
        }
    }
    added
}

/// The cursor for the next incremental `get_entries` call: entry ids are
/// stable and append-only, so the newest row is the position to resume from.
pub(crate) fn entries_cursor(rows: &[EntryRow]) -> Option<String> {
    rows.last()
        .map(|row| row.id.clone())
        .filter(|id| !id.is_empty())
}

/// Footer text for a summarization retry, labelled by what pi is summarizing.
pub(crate) fn summarization_retry_note(
    source: &str,
    reason: &str,
    attempt: u64,
    max_attempts: u64,
) -> String {
    let what = match (source, reason) {
        ("branchSummary", _) => "Branch summary",
        ("compaction", "threshold" | "overflow") => "Auto-compaction summary",
        _ => "Compaction summary",
    };
    if max_attempts > 1 && attempt > 0 {
        format!("{what} retry {attempt}/{max_attempts}")
    } else if max_attempts > 1 {
        format!("{what} retry (of {max_attempts})")
    } else {
        format!("{what} retry")
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ForkPoint {
    pub entry_id: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BashRecord {
    pub id: String,
    pub command: String,
    pub output: String,
    pub exit_code: Option<i64>,
    pub running: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Stats {
    pub user_messages: u64,
    pub assistant_messages: u64,
    pub tool_calls: u64,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cache_read: u64,
    pub cost: f64,
    pub context_window: u64,
    pub context_tokens: Option<u64>,
    pub context_percent: Option<f64>,
}

impl Stats {
    pub fn from_value(v: &Value) -> Self {
        let tokens = v.get("tokens").cloned().unwrap_or(Value::Null);
        let ctx = v.get("contextUsage").cloned().unwrap_or(Value::Null);
        Self {
            user_messages: u(v, "userMessages"),
            assistant_messages: u(v, "assistantMessages"),
            tool_calls: u(v, "toolCalls"),
            tokens_in: u(&tokens, "input"),
            tokens_out: u(&tokens, "output"),
            cache_read: u(&tokens, "cacheRead"),
            cost: f(v, "cost"),
            context_window: u(&ctx, "contextWindow"),
            context_tokens: ctx.get("tokens").and_then(|t| t.as_u64()),
            context_percent: ctx.get("percent").and_then(|p| p.as_f64()),
        }
    }

    pub fn percent(&self) -> f32 {
        self.context_percent
            .map(|p| p as f32)
            .or_else(|| {
                let used = self.context_tokens?;
                if self.context_window == 0 {
                    None
                } else {
                    Some(used as f32 / self.context_window as f32 * 100.0)
                }
            })
            .unwrap_or(0.0)
            .clamp(0.0, 100.0)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Status {
    pub model: Option<ModelInfo>,
    pub thinking_level: String,
    pub streaming: bool,
    pub compacting: bool,
    /// True while the current compaction was started by pi (threshold/overflow).
    pub auto_compacting: bool,
    pub auto_compaction: bool,
    pub auto_retry: bool,
    pub session_name: String,
    pub session_id: String,
    pub session_file: String,
    pub message_count: u64,
    pub pending: u64,
    pub steering_mode: String,
    pub follow_up_mode: String,
}

impl Status {
    pub fn apply(&mut self, v: &Value) {
        if let Some(model) = v.get("model") {
            self.model = Some(ModelInfo::from_value(model));
        }
        self.thinking_level = s(v, "thinkingLevel");
        self.streaming = b(v, "isStreaming");
        self.compacting = b(v, "isCompacting");
        self.auto_compaction = b(v, "autoCompactionEnabled");
        self.auto_retry = b(v, "autoRetryEnabled");
        // `sessionName` is omitted when the session has no name yet; keep the
        // last known name instead of wiping it on every state refresh.
        if let Some(name) = os(v, "sessionName") {
            self.session_name = name;
        }
        self.session_id = s(v, "sessionId");
        self.session_file = s(v, "sessionFile");
        self.message_count = u(v, "messageCount");
        self.pending = u(v, "pendingMessageCount");
        self.steering_mode = s(v, "steeringMode");
        self.follow_up_mode = s(v, "followUpMode");
    }
}

/// The record pi expects when an extension dialog is dismissed. Kept here so the
/// protocol shape is unit-tested next to the other payload parsers.
pub(crate) fn extension_cancel_payload(request_id: &str) -> Value {
    serde_json::json!({
        "type": "extension_ui_response",
        "id": request_id,
        "cancelled": true,
    })
}

// ---------------------------------------------------------------- suggestions

/// What a suggestion asks the client to do. Every arm maps onto an RPC
/// command, an existing dialog or a view switch — nothing here invents work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SuggestAction {
    Compact,
    AutoCompaction,
    AutoRetry,
    Stop,
    ClearQueue,
    PickModel,
    NewSession,
    Stats,
    Sessions,
    Tree,
    Trust,
}

/// How a suggestion should read in the row: a plain action, something about
/// the context window, something about sessions, or something pi could not
/// confirm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SuggestKind {
    Action,
    Context,
    Session,
    Caution,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SuggestItem {
    pub label: String,
    pub tooltip: String,
    pub kind: SuggestKind,
    pub action: SuggestAction,
}

impl SuggestItem {
    fn new(label: &str, tooltip: &str, kind: SuggestKind, action: SuggestAction) -> Self {
        Self {
            label: label.to_string(),
            tooltip: tooltip.to_string(),
            kind,
            action,
        }
    }
}

/// At most this many chips: pi's TUI keeps its hint line to one row.
pub(crate) const SUGGEST_LIMIT: usize = 4;

/// What the composer can offer next, derived only from what pi reported.
///
/// `models` is how many models pi advertised, `trusted` is `Some(true|false)`
/// only when a trust record was actually found, and `sessions` is how many
/// session files the read-only indexer saw. Anything unknown stays unknown: a
/// missing trust record never turns into a "trusted" chip.
pub(crate) fn suggestions(
    status: &Status,
    stats: &Stats,
    models: usize,
    trusted: Option<bool>,
    sessions: usize,
) -> Vec<SuggestItem> {
    let mut items: Vec<SuggestItem> = Vec::new();

    if status.streaming {
        items.push(SuggestItem::new(
            "Stop pi",
            "Abort the run that is streaming now",
            SuggestKind::Action,
            SuggestAction::Stop,
        ));
        if status.pending > 0 {
            items.push(SuggestItem::new(
                "Clear the queue",
                "Drop the messages pi has queued",
                SuggestKind::Action,
                SuggestAction::ClearQueue,
            ));
        }
    }

    if !status.compacting
        && let Some(percent) = stats.context_percent.filter(|percent| *percent >= 60.0)
    {
        items.push(SuggestItem::new(
            &format!("Compact context ({percent:.0}%)"),
            "Ask pi to summarize the context before it overflows",
            SuggestKind::Context,
            SuggestAction::Compact,
        ));
    }

    if status.model.is_none() && models > 0 {
        items.push(SuggestItem::new(
            "Pick a model",
            "pi has not reported a model yet",
            SuggestKind::Action,
            SuggestAction::PickModel,
        ));
    }

    // Only a record that exists can be shown as a decision.
    match trusted {
        Some(false) => items.push(SuggestItem::new(
            "Trust this project",
            "pi is ignoring .pi/ files and project skills until the project is trusted",
            SuggestKind::Caution,
            SuggestAction::Trust,
        )),
        Some(true) => {}
        None => {}
    }

    if !status.streaming && !status.auto_compaction {
        items.push(SuggestItem::new(
            "Turn on auto-compaction",
            "Let pi compact before the context overflows",
            SuggestKind::Action,
            SuggestAction::AutoCompaction,
        ));
    }

    if !status.streaming && !status.auto_retry {
        items.push(SuggestItem::new(
            "Turn on auto-retry",
            "Let pi retry rate limits and overloads",
            SuggestKind::Action,
            SuggestAction::AutoRetry,
        ));
    }

    if status.session_file.is_empty() && !status.streaming {
        items.push(SuggestItem::new(
            "Start a session",
            "pi has no session file yet",
            SuggestKind::Session,
            SuggestAction::NewSession,
        ));
    }

    if sessions > 0 && !status.streaming {
        items.push(SuggestItem::new(
            &format!("Open a session ({sessions})"),
            "Switch to one of the sessions pi has on disk",
            SuggestKind::Session,
            SuggestAction::Sessions,
        ));
    }

    if !status.streaming {
        items.push(SuggestItem::new(
            "Session stats",
            "Tokens, cost and context for this session",
            SuggestKind::Session,
            SuggestAction::Stats,
        ));
    }

    items.push(SuggestItem::new(
        "Open the tree",
        "Branches and entries of this session",
        SuggestKind::Session,
        SuggestAction::Tree,
    ));

    items.truncate(SUGGEST_LIMIT);
    items
}
