//! Content blocks (text, thinking, tool calls, images) and tool results.

use super::*;

// ---------------------------------------------------------------- blocks

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ToolStatus {
    #[default]
    Running,
    Done,
    Error,
}

impl ToolStatus {
    pub fn label(self) -> &'static str {
        match self {
            ToolStatus::Running => "running",
            ToolStatus::Done => "done",
            ToolStatus::Error => "error",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: String,
    pub output: String,
    pub status: ToolStatus,
    pub duration_ms: u64,
    pub is_error: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Block {
    Text(String),
    Thinking(String),
    Tool(ToolCall),
    Image(String),
    ToolResult {
        id: String,
        name: String,
        text: String,
        is_error: bool,
    },
}

pub(crate) fn parse_block(v: &Value) -> Option<Block> {
    match s(v, "type").as_str() {
        "text" => Some(Block::Text(s(v, "text"))),
        "thinking" => Some(Block::Thinking(s(v, "thinking"))),
        "image" => Some(Block::Image(s(v, "mimeType"))),
        "toolCall" | "tool_call" | "tool_use" => Some(Block::Tool(ToolCall {
            id: s(v, "id"),
            name: s(v, "name"),
            args: pretty(v.get("arguments").unwrap_or(&Value::Null)),
            ..Default::default()
        })),
        _ => None,
    }
}

/// Join the text parts of a content block array.
pub(crate) fn parts_text(parts: &[Value]) -> Option<String> {
    let parts: Vec<String> = parts
        .iter()
        .filter_map(|c| match s(c, "type").as_str() {
            "text" => Some(s(c, "text")),
            "image" => {
                let mime = s(c, "mimeType");
                Some(if mime.is_empty() {
                    "[image]".to_string()
                } else {
                    format!("[image {mime}]")
                })
            }
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

/// Extract human readable text from a tool result payload.
pub(crate) fn result_text(v: &Value) -> String {
    if let Some(text) = v.as_str() {
        // pi stores some tool payloads as JSON encoded inside a string; unwrap
        // one level so cards show the text instead of the serialized array.
        let trimmed = text.trim_start();
        if (trimmed.starts_with('[') || trimmed.starts_with('{'))
            && let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
        {
            return result_text(&parsed);
        }
        return text.trim_end().to_string();
    }
    if let Some(text) = v.as_array().and_then(|p| parts_text(p)) {
        return text.trim_end().to_string();
    }
    if let Some(text) = v
        .get("content")
        .and_then(|c| c.as_array())
        .and_then(|p| parts_text(p))
    {
        return text.trim_end().to_string();
    }
    if let Some(text) = v.get("output").and_then(|c| c.as_str()) {
        return text.to_string();
    }
    if let Some(text) = v.get("text").and_then(|c| c.as_str()) {
        return text.to_string();
    }
    pretty(v)
}
