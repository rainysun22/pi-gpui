//! Agent messages: roles, block ownership and per-message metadata.

use super::*;

// ---------------------------------------------------------------- messages

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    User,
    Assistant,
    System,
    ToolResult,
    Bash,
    Compaction,
    Custom,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Role::User => "You",
            Role::Assistant => "Assistant",
            Role::System => "System",
            Role::ToolResult => "Tool result",
            Role::Bash => "Bash",
            Role::Compaction => "Session compacted",
            Role::Custom => "Custom",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Msg {
    pub id: String,
    pub role: Role,
    pub blocks: Vec<Block>,
    pub usage: Option<Usage>,
    pub stop: String,
    pub error: Option<String>,
    #[allow(dead_code)]
    pub timestamp: u64,
    pub label: String,
    pub model: String,
    pub streaming: bool,
}

impl Msg {
    pub fn from_value(v: &Value, id: String) -> Self {
        let role = match s(v, "role").as_str() {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "system" => Role::System,
            "toolResult" => Role::ToolResult,
            "bashExecution" => Role::Bash,
            "compactionSummary" => Role::Compaction,
            _ => Role::Custom,
        };
        let mut blocks = Vec::new();
        let mut label = String::new();
        match role {
            Role::User => match v.get("content") {
                Some(Value::String(text)) => blocks.push(Block::Text(text.clone())),
                Some(Value::Array(items)) => {
                    blocks.extend(items.iter().filter_map(parse_block));
                }
                _ => {}
            },
            Role::Assistant => {
                if let Some(items) = v.get("content").and_then(|c| c.as_array()) {
                    blocks.extend(items.iter().filter_map(parse_block));
                }
            }
            Role::System => blocks.push(Block::Text(s(v, "content"))),
            Role::ToolResult => {
                let payload = v.get("content").cloned().unwrap_or(Value::Null);
                blocks.push(Block::ToolResult {
                    id: s(v, "toolCallId"),
                    name: s(v, "toolName"),
                    text: result_text(&payload),
                    is_error: b(v, "isError"),
                });
            }
            Role::Bash => {
                label = s(v, "command");
                blocks.push(Block::Text(s(v, "output")));
            }
            Role::Compaction => {
                let before = v.get("tokensBefore").and_then(|t| t.as_u64());
                if let Some(before) = before {
                    label = format!("{} tokens summarized", format_tokens(before));
                }
                let summary = if s(v, "summary").is_empty() {
                    result_text(&v.get("content").cloned().unwrap_or(Value::Null))
                } else {
                    s(v, "summary")
                };
                blocks.push(Block::Text(summary));
            }
            Role::Custom => {
                let text = if let Some(t) = v.get("content") {
                    result_text(t)
                } else {
                    pretty(v)
                };
                blocks.push(Block::Text(text));
            }
        }
        Self {
            id,
            role,
            blocks,
            usage: Usage::from_value(v.get("usage").unwrap_or(&Value::Null)),
            stop: s(v, "stopReason"),
            error: os(v, "errorMessage"),
            timestamp: u(v, "timestamp"),
            label,
            model: s(v, "model"),
            streaming: false,
        }
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            match block {
                Block::Text(t) | Block::Thinking(t) => {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(t);
                }
                Block::Tool(tc) => {
                    out.push_str(&format!(
                        "\n[{} {}]\n{}",
                        tc.name,
                        tc.status.label(),
                        tc.output
                    ));
                }
                Block::ToolResult { text, .. } => {
                    out.push('\n');
                    out.push_str(text);
                }
                Block::Image(mime) => out.push_str(&format!("\n[image {mime}]")),
            }
        }
        out
    }

    pub fn block_at(&mut self, ix: usize, kind: &str) -> &mut Block {
        while self.blocks.len() <= ix {
            self.blocks.push(match kind {
                "thinking" => Block::Thinking(String::new()),
                "tool" => Block::Tool(ToolCall::default()),
                _ => Block::Text(String::new()),
            });
        }
        &mut self.blocks[ix]
    }

    #[allow(dead_code)]
    pub fn tool_count(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| matches!(b, Block::Tool(_)))
            .count()
    }
}
