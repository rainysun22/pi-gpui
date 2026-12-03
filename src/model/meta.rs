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

/// One session-log entry as the inspector shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryRow {
    pub id: String,
    pub kind: String,
    pub preview: String,
}

/// Keep the entry list in step with `entry_appended` without a reload.
///
/// Returns `true` when the row is new; an existing row is updated in place so
/// the list order stays the session's order.
pub fn upsert_entry(rows: &mut Vec<EntryRow>, row: EntryRow) -> bool {
    if let Some(existing) = rows.iter_mut().find(|existing| existing.id == row.id) {
        existing.kind = row.kind;
        existing.preview = row.preview;
        return false;
    }
    rows.push(row);
    true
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
