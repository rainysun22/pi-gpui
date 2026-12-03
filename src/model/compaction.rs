//! Compaction events as pi reports them, including the forward-compatible
//! `auto_compaction_*` spelling.

use super::*;

// ------------------------------------------------------------ compaction

/// Who started a compaction run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CompactionKind {
    #[default]
    Manual,
    /// pi compacted on its own because the context was full.
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CompactionPhase {
    #[default]
    Start,
    End,
}

/// A compacted view of `compaction_start`/`compaction_end` (and the
/// `auto_compaction_*` spelling some pi builds use).
#[derive(Clone, Debug, Default)]
pub(crate) struct CompactionEvent {
    pub kind: CompactionKind,
    pub phase: CompactionPhase,
    pub reason: String,
    pub aborted: bool,
    pub error: Option<String>,
    pub tokens_before: u64,
    pub tokens_after: u64,
}

impl CompactionEvent {
    pub fn label(&self) -> &'static str {
        match self.kind {
            CompactionKind::Manual => "Compaction",
            CompactionKind::Auto => "Auto-compaction",
        }
    }

    pub fn is_auto(&self) -> bool {
        self.kind == CompactionKind::Auto
    }
}

/// pi reports `reason` as `manual`, `threshold` or `overflow`; the latter two are
/// situations pi resolved by itself. `auto_compaction_*` events are treated as
/// automatic regardless, so both spellings end up in the same UI state.
pub(crate) fn parse_compaction(value: &Value) -> Option<CompactionEvent> {
    let (phase, prefixed_auto) = match s(value, "type").as_str() {
        "compaction_start" => (CompactionPhase::Start, false),
        "compaction_end" => (CompactionPhase::End, false),
        "auto_compaction_start" => (CompactionPhase::Start, true),
        "auto_compaction_end" => (CompactionPhase::End, true),
        _ => return None,
    };
    let reason = s(value, "reason");
    let automatic = prefixed_auto || matches!(reason.as_str(), "threshold" | "overflow");
    let result = value.get("result").unwrap_or(&Value::Null);
    Some(CompactionEvent {
        kind: if automatic {
            CompactionKind::Auto
        } else {
            CompactionKind::Manual
        },
        phase,
        reason,
        aborted: b(value, "aborted"),
        error: value
            .get("errorMessage")
            .and_then(Value::as_str)
            .filter(|message| !message.is_empty())
            .map(|message| message.to_string()),
        tokens_before: result
            .get("tokensBefore")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        tokens_after: result
            .get("estimatedTokensAfter")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    })
}
