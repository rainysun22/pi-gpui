//! Facts the pi-gpui bridge extension reports back over `extension_ui_request`.
//!
//! The extension answers two read-only commands (`pi-gpui:sessions` and
//! `pi-gpui:env`) with a `notify` whose message starts with [`MARKER`]. Those
//! payloads are protocol data, so parsing lives here, next to the other
//! protocol models.

use serde_json::Value;

use super::{f, s, u};

/// Prefix the extension puts in front of the JSON it reports.
pub(crate) const MARKER: &str = "pi-gpui:json:";

/// One row of pi's session store, as reported by `SessionManager.listAll`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SessionEntry {
    pub path: String,
    pub id: String,
    pub cwd: String,
    /// Explicit name (`/name`), when the session has one.
    pub name: String,
    /// Session this one was forked from.
    pub parent: String,
    /// Last-modified time, milliseconds since the epoch.
    pub modified: f64,
    pub messages: u64,
    /// First user message, used when there is no name.
    pub title: String,
}

impl SessionEntry {
    pub(crate) fn from_value(v: &Value) -> Self {
        Self {
            path: s(v, "path"),
            id: s(v, "id"),
            cwd: s(v, "cwd"),
            name: s(v, "name"),
            parent: s(v, "parent"),
            modified: f(v, "modified"),
            messages: u(v, "messages"),
            title: s(v, "title"),
        }
    }

    /// What the sidebar shows for this session.
    pub(crate) fn label(&self) -> String {
        for candidate in [&self.name, &self.title] {
            if !candidate.trim().is_empty() {
                // Titles come from the first user message and may wrap; the
                // sidebar row is one line.
                return candidate.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
        self.path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.path)
            .to_string()
    }

    /// Date part of the session file name (`2026-12-03T04-22-58-602Z_01a2…`),
    /// which is stable even for sessions pi never titled.
    pub(crate) fn stamp(&self) -> String {
        let name = self
            .path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_string();
        name.split('_').next().unwrap_or_default().to_string()
    }
}

/// A server pi knows about but has not necessarily reached.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct McpEntry {
    pub name: String,
    /// `user`, `project`, `extension` …
    pub scope: String,
    /// `stdio` or `http`.
    pub transport: String,
}

/// What `pi-gpui:env` reports: the session's cwd, trust, settings, packages.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EnvFacts {
    pub cwd: String,
    /// `None` when the extension could not ask pi.
    pub trusted: Option<bool>,
    pub packages: Vec<String>,
    /// Effective settings as key/value pairs, sorted by key.
    pub settings: Vec<(String, String)>,
    pub mcp: Vec<McpEntry>,
    pub error: String,
}

impl EnvFacts {
    pub(crate) fn from_value(v: &Value) -> Self {
        let mut settings: Vec<(String, String)> = v
            .get("settings")
            .and_then(|value| value.as_object())
            .map(|object| {
                object
                    .iter()
                    .map(|(key, value)| (key.clone(), preview(value)))
                    .collect()
            })
            .unwrap_or_default();
        settings.sort_by(|a, b| a.0.cmp(&b.0));
        Self {
            cwd: s(v, "cwd"),
            trusted: v.get("trusted").and_then(|value| value.as_bool()),
            packages: v
                .get("packages")
                .and_then(|value| value.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            settings,
            mcp: v
                .get("mcp")
                .and_then(|value| value.as_array())
                .map(|items| items.iter().map(McpEntry::from_value).collect())
                .unwrap_or_default(),
            error: s(v, "error"),
        }
    }
}

impl McpEntry {
    pub(crate) fn from_value(v: &Value) -> Self {
        Self {
            name: s(v, "name"),
            scope: s(v, "scope"),
            transport: s(v, "transport"),
        }
    }
}

/// One decoded bridge message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Payload {
    Sessions {
        cwd: String,
        sessions: Vec<SessionEntry>,
        error: String,
    },
    Env(EnvFacts),
}

impl Payload {
    /// The cwd the payload describes, when it carries one.
    pub(crate) fn cwd(&self) -> &str {
        match self {
            Payload::Sessions { cwd, .. } => cwd,
            Payload::Env(env) => &env.cwd,
        }
    }
}

/// Decode a bridge `notify` message. `None` means the notification is not ours.
pub(crate) fn parse(text: &str) -> Option<Payload> {
    let json = text.trim().strip_prefix(MARKER)?;
    let value: Value = serde_json::from_str(json).ok()?;
    match s(&value, "kind").as_str() {
        "sessions" => Some(Payload::Sessions {
            cwd: s(&value, "cwd"),
            sessions: value
                .get("sessions")
                .and_then(|items| items.as_array())
                .map(|items| items.iter().map(SessionEntry::from_value).collect())
                .unwrap_or_default(),
            error: s(&value, "error"),
        }),
        "env" => Some(Payload::Env(EnvFacts::from_value(&value))),
        _ => None,
    }
}

/// Compact one-line rendering of a settings value for the About dialog.
pub(crate) fn preview(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let text = text.replace('\n', " ");
    if text.chars().count() > 48 {
        let cut: String = text.chars().take(48).collect();
        return format!("{cut}…");
    }
    text
}

/// `3m`, `5h`, `2d` for the session list; empty when the time is unknown.
pub(crate) fn ago(modified_ms: f64, now_ms: f64) -> String {
    if modified_ms <= 0.0 {
        return String::new();
    }
    let seconds = ((now_ms - modified_ms) / 1000.0).max(0.0) as u64;
    match seconds {
        0..=59 => "now".to_string(),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86_399 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

/// Milliseconds since the epoch, for comparing against `SessionEntry::modified`.
pub(crate) fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as f64)
        .unwrap_or(0.0)
}
