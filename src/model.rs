//! Session model: turns pi's RPC JSON into renderable blocks.
//!
//! Everything here is plain data with no GPUI dependency, so it can be
//! unit-tested without a window.

use serde_json::Value;
use std::collections::HashSet;

pub fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

pub fn os(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| x.as_str()).map(|x| x.to_string())
}

pub fn b(v: &Value, k: &str) -> bool {
    v.get(k).and_then(|x| x.as_bool()).unwrap_or(false)
}

pub fn u(v: &Value, k: &str) -> u64 {
    v.get(k).and_then(|x| x.as_u64()).unwrap_or(0)
}

pub fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(|x| x.as_f64()).unwrap_or_else(|| {
        v.get(k)
            .and_then(|x| x.as_str())
            .and_then(|x| x.parse().ok())
            .unwrap_or(0.0)
    })
}

pub fn pretty(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Array(_) | Value::Object(_) => serde_json::to_string_pretty(v).unwrap_or_default(),
        other => other.to_string(),
    }
}

pub fn format_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

pub fn format_cost(cost: f64) -> String {
    if cost >= 1.0 {
        format!("${cost:.2}")
    } else if cost >= 0.01 {
        format!("${cost:.3}")
    } else {
        format!("${cost:.4}")
    }
}

// ---------------------------------------------------------------- usage

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub total: u64,
    pub cost: f64,
}

impl Usage {
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let input = u(v, "input");
        let output = u(v, "output");
        if input == 0 && output == 0 && u(v, "totalTokens") == 0 {
            return None;
        }
        let total = {
            let t = u(v, "totalTokens");
            if t > 0 {
                t
            } else {
                input + output + u(v, "cacheRead") + u(v, "cacheWrite")
            }
        };
        let cost = v
            .get("cost")
            .map(|c| f(c, "total"))
            .unwrap_or_else(|| f(v, "cost"));
        Some(Self {
            input,
            output,
            cache_read: u(v, "cacheRead"),
            cache_write: u(v, "cacheWrite"),
            total,
            cost,
        })
    }

    pub fn summary(&self) -> String {
        let mut out = format!(
            "in {} · out {}",
            format_tokens(self.input),
            format_tokens(self.output)
        );
        if self.cache_read > 0 {
            out.push_str(&format!(" · cache {}", format_tokens(self.cache_read)));
        }
        if self.cost > 0.0 {
            out.push_str(&format!(" · {}", format_cost(self.cost)));
        }
        out
    }
}

// ---------------------------------------------------------------- blocks

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ToolStatus {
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
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: String,
    pub output: String,
    pub status: ToolStatus,
    pub duration_ms: u64,
    pub is_error: bool,
}

#[derive(Clone, Debug)]
pub enum Block {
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

fn parse_block(v: &Value) -> Option<Block> {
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
fn parts_text(parts: &[Value]) -> Option<String> {
    let parts: Vec<String> = parts
        .iter()
        .filter_map(|c| match s(c, "type").as_str() {
            "text" => Some(s(c, "text")),
            "image" => Some(format!("[image {}]", s(c, "mimeType"))),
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
pub fn result_text(v: &Value) -> String {
    if let Some(text) = v.as_str() {
        // pi stores some tool payloads as JSON encoded inside a string; unwrap
        // one level so cards show the text instead of the serialized array.
        let trimmed = text.trim_start();
        if (trimmed.starts_with('[') || trimmed.starts_with('{'))
            && let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
        {
            return result_text(&parsed);
        }
        return text.to_string();
    }
    if let Some(text) = v.as_array().and_then(|p| parts_text(p)) {
        return text;
    }
    if let Some(text) = v
        .get("content")
        .and_then(|c| c.as_array())
        .and_then(|p| parts_text(p))
    {
        return text;
    }
    if let Some(text) = v.get("output").and_then(|c| c.as_str()) {
        return text.to_string();
    }
    if let Some(text) = v.get("text").and_then(|c| c.as_str()) {
        return text.to_string();
    }
    pretty(v)
}

// ---------------------------------------------------------------- messages

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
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
pub struct Msg {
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

// ---------------------------------------------------------------- conversation

#[derive(Default)]
pub struct Conversation {
    pub messages: Vec<Msg>,
    pub streaming: Option<Msg>,
    pub expanded: HashSet<String>,
    pub version: u64,
    next_id: u64,
}

impl Conversation {
    pub fn clear(&mut self) {
        self.messages.clear();
        self.streaming = None;
        self.version += 1;
    }

    pub fn rows(&self) -> usize {
        self.messages.len() + usize::from(self.streaming.is_some())
    }

    pub fn row(&self, ix: usize) -> Option<&Msg> {
        if ix < self.messages.len() {
            self.messages.get(ix)
        } else {
            self.streaming.as_ref()
        }
    }

    pub fn is_expanded(&self, id: &str) -> bool {
        self.expanded.contains(id)
    }

    pub fn toggle_expanded(&mut self, id: &str) -> bool {
        let now = if self.expanded.remove(id) {
            false
        } else {
            self.expanded.insert(id.to_string());
            true
        };
        self.version += 1;
        now
    }

    pub fn load(&mut self, list: &[Value]) {
        let mut messages = Vec::new();
        for (ix, value) in list.iter().enumerate() {
            messages.push(Msg::from_value(
                value,
                format!("m{ix}-{}", u(value, "timestamp")),
            ));
        }
        messages.retain(|m| m.role != Role::System);
        self.attach_tool_results(&mut messages);
        self.messages = messages;
        self.streaming = None;
        self.version += 1;
    }

    /// Tool results arrive as their own messages; fold them into the tool call
    /// they belong to and drop the duplicate bubble.
    fn attach_tool_results(&mut self, messages: &mut Vec<Msg>) {
        let updates: Vec<(String, String, bool)> = messages
            .iter()
            .flat_map(|m| m.blocks.iter())
            .filter_map(|block| match block {
                Block::ToolResult {
                    id, text, is_error, ..
                } if !id.is_empty() => Some((id.clone(), text.clone(), *is_error)),
                _ => None,
            })
            .collect();
        if updates.is_empty() {
            return;
        }
        let mut attached = HashSet::new();
        for (id, text, is_error) in updates {
            if let Some(tc) = find_tool_in(messages, &id) {
                tc.output = text;
                tc.is_error = is_error;
                tc.status = if is_error {
                    ToolStatus::Error
                } else {
                    ToolStatus::Done
                };
                attached.insert(id);
            }
        }
        messages.retain(|m| {
            !matches!(m.role, Role::ToolResult)
                || !m.blocks.iter().any(|block| match block {
                    Block::ToolResult { id, .. } => attached.contains(id),
                    _ => false,
                })
        });
    }

    fn find_tool_mut(&mut self, id: &str) -> Option<&mut ToolCall> {
        if let Some(msg) = self.streaming.as_mut()
            && let Some(tc) = find_tool_in_msg(msg, id)
        {
            return Some(tc);
        }
        for msg in self.messages.iter_mut().rev() {
            if let Some(tc) = find_tool_in_msg(msg, id) {
                return Some(tc);
            }
        }
        None
    }

    /// Apply one protocol event. Returns true when the render model changed.
    pub fn apply(&mut self, v: &Value) -> bool {
        match s(v, "type").as_str() {
            "message_start" => {
                let message = v.get("message").cloned().unwrap_or(Value::Null);
                if s(&message, "role") == "assistant" {
                    let id = self.alloc_id("stream");
                    let mut msg = Msg::from_value(&message, id);
                    msg.streaming = true;
                    self.streaming = Some(msg);
                    self.version += 1;
                    true
                } else {
                    false
                }
            }
            "message_update" => {
                let ev = v
                    .get("assistantMessageEvent")
                    .cloned()
                    .unwrap_or(Value::Null);
                let usage = Usage::from_value(v.get("usage").unwrap_or(&Value::Null));
                let Some(msg) = self.streaming.as_mut() else {
                    return false;
                };
                match s(&ev, "type").as_str() {
                    "start" => {}
                    "text_start" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        if !matches!(msg.block_at(ix, "text"), Block::Text(_)) {
                            *msg.block_at(ix, "text") = Block::Text(String::new());
                        }
                    }
                    "text_delta" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        let delta = s(&ev, "delta");
                        if let Block::Text(text) = msg.block_at(ix, "text") {
                            text.push_str(&delta);
                        }
                    }
                    "text_end" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        let content = s(&ev, "content");
                        if let Block::Text(text) = msg.block_at(ix, "text") {
                            *text = content;
                        }
                    }
                    "thinking_start" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        if !matches!(msg.block_at(ix, "thinking"), Block::Thinking(_)) {
                            *msg.block_at(ix, "thinking") = Block::Thinking(String::new());
                        }
                    }
                    "thinking_delta" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        let delta = s(&ev, "delta");
                        if let Block::Thinking(text) = msg.block_at(ix, "thinking") {
                            text.push_str(&delta);
                        }
                    }
                    "thinking_end" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        let content = s(&ev, "content");
                        if let Block::Thinking(text) = msg.block_at(ix, "thinking") {
                            *text = content;
                        }
                    }
                    "toolcall_start" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        let id = s(&ev, "id");
                        let name = s(&ev, "toolName");
                        let block = msg.block_at(ix, "tool");
                        let tc = match block {
                            Block::Tool(tc) => tc,
                            other => {
                                *other = Block::Tool(ToolCall::default());
                                match other {
                                    Block::Tool(tc) => tc,
                                    _ => unreachable!(),
                                }
                            }
                        };
                        if !id.is_empty() {
                            tc.id = id;
                        }
                        if !name.is_empty() {
                            tc.name = name;
                        }
                    }
                    "toolcall_delta" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        let delta = s(&ev, "delta");
                        if let Block::Tool(tc) = msg.block_at(ix, "tool") {
                            tc.args.push_str(&delta);
                        }
                    }
                    "toolcall_end" => {
                        let ix = u(&ev, "contentIndex") as usize;
                        let call = ev.get("toolCall").cloned().unwrap_or(Value::Null);
                        if let Block::Tool(tc) = msg.block_at(ix, "tool") {
                            if !s(&call, "id").is_empty() {
                                tc.id = s(&call, "id");
                            }
                            if !s(&call, "name").is_empty() {
                                tc.name = s(&call, "name");
                            }
                            if let Some(args) = call.get("arguments") {
                                tc.args = pretty(args);
                            }
                            tc.status = ToolStatus::Running;
                        }
                    }
                    "done" => {
                        if let Some(final_msg) = ev.get("message")
                            && let Some(u) =
                                Usage::from_value(final_msg.get("usage").unwrap_or(&Value::Null))
                        {
                            msg.usage = Some(u);
                        }
                    }
                    "error" => {
                        msg.error = os(&ev, "error").or_else(|| Some(s(&ev, "reason")));
                    }
                    _ => {}
                }
                if usage.is_some() {
                    msg.usage = usage;
                }
                self.version += 1;
                true
            }
            "message_end" => {
                let message = v.get("message").cloned().unwrap_or(Value::Null);
                let role = s(&message, "role");
                let id = if role == "assistant" {
                    self.streaming
                        .as_ref()
                        .map(|m| m.id.clone())
                        .unwrap_or_else(|| self.alloc_id("msg"))
                } else {
                    self.alloc_id("msg")
                };
                let msg = Msg::from_value(&message, id);
                if role == "assistant" {
                    self.streaming = None;
                }
                self.messages.push(msg);
                self.version += 1;
                true
            }
            "tool_execution_start" => {
                let id = s(v, "toolCallId");
                let name = s(v, "toolName");
                if let Some(tc) = self.find_tool_mut(&id) {
                    tc.name = name;
                    tc.status = ToolStatus::Running;
                    if let Some(args) = v.get("args").filter(|a| !a.is_null()) {
                        tc.args = pretty(args);
                    }
                }
                self.version += 1;
                true
            }
            "tool_execution_update" => {
                let id = s(v, "toolCallId");
                let next = result_text(v.get("partialResult").unwrap_or(&Value::Null));
                if let Some(tc) = self.find_tool_mut(&id) {
                    if tc.output.is_empty() || next.starts_with(&tc.output) {
                        tc.output = next;
                    } else if !tc.output.ends_with(&next) {
                        tc.output.push_str(&next);
                    }
                }
                self.version += 1;
                true
            }
            "tool_execution_end" => {
                let id = s(v, "toolCallId");
                let text = result_text(v.get("result").unwrap_or(&Value::Null));
                let is_error = b(v, "isError");
                if let Some(tc) = self.find_tool_mut(&id) {
                    tc.output = text;
                    tc.is_error = is_error;
                    tc.status = if is_error {
                        ToolStatus::Error
                    } else {
                        ToolStatus::Done
                    };
                    tc.duration_ms = u(v, "durationMs");
                }
                self.version += 1;
                true
            }
            "agent_end" => {
                if let Some(messages) = v.get("messages").and_then(|m| m.as_array()) {
                    self.load(messages);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn alloc_id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}-{}", self.next_id)
    }
}

fn find_tool_in_msg<'a>(msg: &'a mut Msg, id: &str) -> Option<&'a mut ToolCall> {
    msg.blocks.iter_mut().find_map(|block| match block {
        Block::Tool(tc) if tc.id == id && !id.is_empty() => Some(tc),
        _ => None,
    })
}

fn find_tool_in<'a>(messages: &'a mut [Msg], id: &str) -> Option<&'a mut ToolCall> {
    for msg in messages.iter_mut().rev() {
        if let Some(tc) = find_tool_in_msg(msg, id) {
            return Some(tc);
        }
    }
    None
}

// ---------------------------------------------------------------- meta

#[derive(Clone, Debug, Default)]
pub struct ModelInfo {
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
pub struct CmdInfo {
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
pub struct EntryInfo {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub depth: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ForkPoint {
    pub entry_id: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct BashRecord {
    pub id: String,
    pub command: String,
    pub output: String,
    pub exit_code: Option<i64>,
    pub running: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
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
pub struct Status {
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
        self.session_name = s(v, "sessionName");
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
pub fn extension_cancel_payload(request_id: &str) -> Value {
    serde_json::json!({
        "type": "extension_ui_response",
        "id": request_id,
        "cancelled": true,
    })
}

// ------------------------------------------------------------ compaction

/// Who started a compaction run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompactionKind {
    #[default]
    Manual,
    /// pi compacted on its own because the context was full.
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompactionPhase {
    #[default]
    Start,
    End,
}

/// A compacted view of `compaction_start`/`compaction_end` (and the
/// `auto_compaction_*` spelling some pi builds use).
#[derive(Clone, Debug, Default)]
pub struct CompactionEvent {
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
pub fn parse_compaction(value: &Value) -> Option<CompactionEvent> {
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

// ---------------------------------------------------------------- sessions

#[derive(Clone, Debug, Default)]
pub struct SessionRef {
    pub path: String,
    pub title: String,
    pub modified: u64,
}

/// Local pi installation facts, read straight from disk.
#[derive(Default, Clone)]
pub struct RuntimeInfo {
    pub version: String,
    pub install_dir: String,
    pub settings_path: String,
    pub provider: String,
    pub model: String,
    pub thinking: String,
    pub steering_mode: String,
    pub packages: Vec<String>,
    pub skills: Vec<String>,
    /// (provider id, auth kind, model count)
    pub providers: Vec<(String, String, usize)>,
    pub mcp_servers: Vec<String>,
}

fn pi_agent_dir() -> Option<std::path::PathBuf> {
    if let Ok(dir) = std::env::var("PI_CODING_AGENT_DIR") {
        let dir = dir.trim();
        if !dir.is_empty() {
            return Some(std::path::PathBuf::from(dir));
        }
    }
    crate::rpc::home_dir().map(|home| home.join(".pi").join("agent"))
}

/// One skill found on disk. The app prefers the ones pi reports through
/// `get_commands`; these are only used before pi answers, or when it is down.
#[derive(Clone, Debug)]
pub struct SkillRef {
    pub name: String,
    pub path: String,
    pub scope: String,
}

/// Skills pi would discover for `cwd`: project dirs from the working directory up
/// to the repo root, then the user-level dirs. Project skills win on name clash.
pub fn scan_skills(cwd: &str) -> Vec<SkillRef> {
    let cwd_path = std::path::PathBuf::from(cwd);
    let home = crate::rpc::home_dir();
    let mut roots: Vec<(std::path::PathBuf, &'static str)> = Vec::new();
    for ancestor in cwd_path.ancestors() {
        roots.push((ancestor.join(".pi").join("skills"), "project"));
        roots.push((ancestor.join(".agents").join("skills"), "project"));
        // pi walks up to the repository root (or the home directory).
        if ancestor.join(".git").exists() || home.as_deref() == Some(ancestor) {
            break;
        }
    }
    if let Some(agent) = pi_agent_dir() {
        roots.push((agent.join("skills"), "user"));
    }
    if let Some(home) = &home {
        roots.push((home.join(".agents").join("skills"), "user"));
    }

    let mut found: Vec<SkillRef> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (root, scope) in roots {
        for path in find_skill_files(&root, 4) {
            let name = skill_name(&path);
            if name.is_empty() || !seen.insert(name.clone()) {
                continue;
            }
            found.push(SkillRef {
                name,
                path: path.display().to_string(),
                scope: scope.to_string(),
            });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn find_skill_files(dir: &std::path::Path, depth: usize) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if depth == 0 {
        return out;
    }
    let skill = dir.join("SKILL.md");
    if skill.is_file() {
        out.push(skill);
        return out;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut dirs: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        dirs.sort();
        for child in dirs {
            out.extend(find_skill_files(&child, depth - 1));
        }
    }
    out
}

fn skill_name(path: &std::path::Path) -> String {
    let dir_name = path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string();
    if let Ok(text) = std::fs::read_to_string(path)
        && let Some(name) = frontmatter_value(&text, "name")
        && !name.is_empty()
    {
        return name;
    }
    dir_name
}

fn frontmatter_value(text: &str, key: &str) -> Option<String> {
    let rest = text.trim_start().strip_prefix("---")?;
    let prefix = format!("{key}:");
    for line in rest.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if let Some(value) = trimmed.strip_prefix(&prefix) {
            return Some(
                value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string(),
            );
        }
    }
    None
}

/// Read `~/.pi/agent` settings, installed releases and available skills.
pub fn runtime_info(cwd: &str) -> RuntimeInfo {
    let mut info = RuntimeInfo::default();
    let Some(agent) = pi_agent_dir() else {
        return info;
    };
    let settings = agent.join("settings.json");
    info.settings_path = settings.display().to_string();
    if let Ok(text) = std::fs::read_to_string(&settings)
        && let Ok(value) = serde_json::from_str::<Value>(&text)
    {
        info.provider = s(&value, "defaultProvider");
        info.model = s(&value, "defaultModel");
        info.thinking = s(&value, "defaultThinkingLevel");
        info.steering_mode = s(&value, "steeringMode");
        if let Some(packages) = value.get("packages").and_then(|p| p.as_array()) {
            info.packages = packages
                .iter()
                .filter_map(|p| p.as_str().map(|p| p.trim_start_matches("npm:").to_string()))
                .collect();
        }
    }
    let releases = agent.join("install").join("releases");
    if let Ok(entries) = std::fs::read_dir(&releases) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().to_str().map(|n| n.to_string()))
            .collect();
        names.sort();
        if let Some(latest) = names.pop() {
            info.install_dir = releases.join(&latest).display().to_string();
            info.version = latest;
        }
    }
    // Providers come from auth.json (never expose the secret) and the model store.
    let auth = agent.join("auth.json");
    let store = agent.join("models-store.json");
    let store_value = std::fs::read_to_string(&store)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let model_count = |id: &str| -> usize {
        store_value
            .as_ref()
            .and_then(|v| v.get(id))
            .and_then(|p| p.get("models"))
            .and_then(|m| m.as_array())
            .map(|m| m.len())
            .unwrap_or(0)
    };
    if let Ok(text) = std::fs::read_to_string(&auth)
        && let Ok(value) = serde_json::from_str::<Value>(&text)
        && let Some(entries) = value.as_object()
    {
        for (id, entry) in entries {
            let kind = s(entry, "type");
            let kind = if kind.is_empty() {
                if entry.get("key").is_some() || entry.get("apiKey").is_some() {
                    "api key".to_string()
                } else {
                    "oauth".to_string()
                }
            } else {
                kind
            };
            info.providers.push((id.clone(), kind, model_count(id)));
        }
        info.providers.sort_by(|a, b| a.0.cmp(&b.0));
    }

    for candidate in ["mcp.json", "mcp-servers.json"] {
        let path = agent.join(candidate);
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(value) = serde_json::from_str::<Value>(&text)
        {
            let servers = value.get("mcpServers").unwrap_or(&value);
            if let Some(map) = servers.as_object() {
                info.mcp_servers = map.keys().cloned().collect();
                info.mcp_servers.sort();
            }
        }
    }

    info.skills = scan_skills(cwd)
        .into_iter()
        .map(|skill| skill.name)
        .collect();
    info
}

/// Drop the YAML frontmatter block so the markdown body starts with its heading.
fn strip_frontmatter(text: &str) -> String {
    let rest = text.trim_start();
    let Some(body) = rest.strip_prefix("---") else {
        return rest.to_string();
    };
    let mut offset = 0usize;
    for line in body.split_inclusive(char::from(10)) {
        offset += line.len();
        if line.trim() == "---" {
            return body[offset..].trim_start().to_string();
        }
    }
    rest.to_string()
}

/// Body of a skill's `SKILL.md`, used by the skills browser.
pub fn skill_doc(path: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(text) if !text.trim().is_empty() => strip_frontmatter(&text),
        Ok(_) => format!("{path} is empty."),
        Err(error) => format!("Could not read {path}: {error}"),
    }
}

fn sessions_root() -> Option<std::path::PathBuf> {
    pi_agent_dir().map(|agent| agent.join("sessions"))
}

/// Pi stores sessions under a directory derived from the cwd:
/// `E:\dsh_workspace\pi-gpui` -> `--E--dsh_workspace-pi-gpui--`.
fn encode_session_dir(cwd: &str) -> String {
    let mut out = String::from("--");
    for ch in cwd.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    out.push_str("--");
    out
}

fn session_title_from_line(line: &str) -> Option<(bool, String)> {
    let value: Value = serde_json::from_str(line).ok()?;
    match s(&value, "type").as_str() {
        "session_info" => {
            let name = s(&value, "name");
            if name.is_empty() {
                None
            } else {
                Some((false, name))
            }
        }
        "message" => {
            let message = value.get("message")?;
            if message.get("role").and_then(|r| r.as_str()) != Some("user") {
                return None;
            }
            let text = match message.get("content") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(parts)) => parts
                    .iter()
                    .filter_map(|part| {
                        if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                            part.get("text").and_then(|t| t.as_str())
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => String::new(),
            };
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                None
            } else {
                Some((true, text))
            }
        }
        _ => None,
    }
}

/// One project's sessions, discovered across `~/.pi/agent/sessions`.
pub struct ProjectSessions {
    pub label: String,
    pub cwd: String,
    pub sessions: Vec<SessionRef>,
}

fn session_cwd(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let first = text.lines().next()?;
    let value: Value = serde_json::from_str(first).ok()?;
    if value.get("type").and_then(|t| t.as_str()) == Some("session") {
        value
            .get("cwd")
            .and_then(|c| c.as_str())
            .map(|s| s.to_string())
    } else {
        None
    }
}

fn basename(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

/// Scan every project directory under the sessions root.
pub fn scan_all_sessions(projects_limit: usize, per_project: usize) -> Vec<ProjectSessions> {
    let Some(root) = sessions_root() else {
        return Vec::new();
    };
    let Ok(dirs) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out: Vec<ProjectSessions> = Vec::new();
    for entry in dirs.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut sessions = Vec::new();
        let mut cwd = String::new();
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            if cwd.is_empty() {
                cwd = session_cwd(&path).unwrap_or_default();
            }
            let modified = file
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            sessions.push(session_ref_for(&path, modified));
        }
        if sessions.is_empty() {
            continue;
        }
        sessions.sort_by_key(|s| std::cmp::Reverse(s.modified));
        sessions.truncate(per_project);
        let label = if cwd.is_empty() {
            dir.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            basename(&cwd)
        };
        out.push(ProjectSessions {
            label,
            cwd,
            sessions,
        });
    }
    out.sort_by(|a, b| {
        let am = a.sessions.first().map(|s| s.modified).unwrap_or(0);
        let bm = b.sessions.first().map(|s| s.modified).unwrap_or(0);
        bm.cmp(&am)
    });
    out.truncate(projects_limit);
    out
}

pub fn scan_sessions(cwd: &str) -> Vec<SessionRef> {
    let Some(dir) = sessions_root().map(|root| root.join(encode_session_dir(cwd))) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let modified = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        out.push(session_ref_for(&path, modified));
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.modified));
    out.truncate(30);
    out
}

fn session_ref_for(path: &std::path::Path, modified: u64) -> SessionRef {
    let mut name = String::new();
    let mut first_user = String::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            if !line.contains("\"session_info\"") && !line.contains("\"role\":\"user\"") {
                continue;
            }
            if let Some((is_user, value)) = session_title_from_line(line) {
                if is_user {
                    if first_user.is_empty() {
                        first_user = value;
                    }
                } else {
                    name = value;
                }
            }
        }
    }
    let title = if name.is_empty() || name == "New thread" {
        if first_user.is_empty() {
            path.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            truncate_chars(&first_user, 56)
        }
    } else {
        name
    };
    SessionRef {
        path: path.to_string_lossy().to_string(),
        title,
        modified,
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unwraps_json_string_tool_payloads() {
        let encoded = Value::String(r#"[{"type":"text","text":"total 8"}]"#.to_string());
        assert_eq!(result_text(&encoded), "total 8");
        assert_eq!(result_text(&json!("plain output")), "plain output");
        assert_eq!(
            result_text(
                &json!({"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]})
            ),
            "a
b"
        );
    }

    #[test]
    fn parses_usage_and_cost() {
        let value = json!({
            "input": 1200,
            "output": 340,
            "cacheRead": 800,
            "cacheWrite": 12,
            "totalTokens": 2352,
            "cost": { "input": 0.001, "output": 0.002, "cacheRead": 0.0001, "cacheWrite": 0.0, "total": 0.0031 }
        });
        let usage = Usage::from_value(&value).expect("usage");
        assert_eq!(usage.input, 1200);
        assert_eq!(usage.output, 340);
        assert_eq!(usage.cache_read, 800);
        assert_eq!(usage.cache_write, 12);
        assert_eq!(usage.total, 2352);
        assert!((usage.cost - 0.0031).abs() < 1e-9);
    }

    #[test]
    fn parses_user_message_shapes() {
        let text = Msg::from_value(&json!({"role": "user", "content": "hello"}), "u1".into());
        assert_eq!(text.role, Role::User);
        assert_eq!(text.text(), "hello");

        let blocks = Msg::from_value(
            &json!({"role": "user", "content": [{"type": "text", "text": "look"}, {"type": "image", "data": "AAA", "mimeType": "image/png"}]}),
            "u2".into(),
        );
        assert!(blocks.text().contains("look"));
        assert_eq!(blocks.blocks.len(), 2);
        assert!(matches!(blocks.blocks[1], Block::Image(_)));
    }

    #[test]
    fn parses_assistant_message_with_tool_call() {
        let value = json!({
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "let me look"},
                {"type": "text", "text": "running ls"},
                {"type": "toolCall", "id": "t1", "name": "bash", "arguments": {"command": "ls"}}
            ],
            "stopReason": "toolUse",
            "usage": {"input": 10, "output": 20, "totalTokens": 30, "cost": {"total": 0.5}},
            "model": "m", "provider": "p", "api": "a", "timestamp": 7
        });
        let msg = Msg::from_value(&value, "a1".into());
        assert_eq!(msg.role, Role::Assistant);
        assert_eq!(msg.stop, "toolUse");
        assert_eq!(msg.tool_count(), 1);
        assert_eq!(msg.model, "m");
        assert_eq!(msg.usage.as_ref().map(|u| u.output), Some(20));
        assert!(msg.text().contains("running ls"));
    }

    #[test]
    fn streams_text_deltas_then_settles_on_message_end() {
        let mut conv = Conversation::default();
        conv.apply(&json!({
            "type": "message_start",
            "message": {"role": "assistant", "content": [], "stopReason": "pending"}
        }));
        for delta in ["he", "llo"] {
            conv.apply(&json!({
                "type": "message_update",
                "assistantMessageEvent": {"type": "text_delta", "contentIndex": 0, "delta": delta}
            }));
        }
        assert_eq!(conv.rows(), 1);
        let streaming = conv.row(0).expect("streaming row");
        assert!(streaming.streaming);
        assert_eq!(streaming.text(), "hello");

        conv.apply(&json!({
            "type": "message_end",
            "message": {
                "role": "assistant",
                "content": [{"type": "text", "text": "hello there"}],
                "stopReason": "stop",
                "usage": {"input": 1, "output": 2, "totalTokens": 3, "cost": {"total": 0.0}}
            }
        }));
        assert_eq!(conv.messages.len(), 1);
        assert_eq!(conv.rows(), 1);
        assert!(!conv.messages[0].streaming);
        assert_eq!(conv.messages[0].text(), "hello there");
    }

    #[test]
    fn tool_execution_updates_matching_call() {
        let mut conv = Conversation::default();
        conv.apply(
            &json!({"type": "message_start", "message": {"role": "assistant", "content": []}}),
        );
        conv.apply(&json!({
            "type": "message_update",
            "assistantMessageEvent": {"type": "toolcall_start", "contentIndex": 0, "id": "t9", "toolName": "bash"}
        }));
        conv.apply(&json!({
            "type": "tool_execution_start",
            "toolCallId": "t9",
            "toolName": "bash",
            "args": {"command": "ls"}
        }));
        conv.apply(&json!({
            "type": "tool_execution_update",
            "toolCallId": "t9",
            "partialResult": {"content": [{"type": "text", "text": "a.txt"}]}
        }));
        conv.apply(&json!({
            "type": "tool_execution_end",
            "toolCallId": "t9",
            "result": {"content": [{"type": "text", "text": "a.txt\nb.txt"}]},
            "isError": false,
            "durationMs": 42
        }));
        assert_eq!(conv.rows(), 1);
        let msg = conv.row(0).expect("streaming row");
        assert_eq!(msg.tool_count(), 1);
        let tool = msg
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Tool(call) => Some(call),
                _ => None,
            })
            .expect("tool block");
        assert_eq!(tool.status, ToolStatus::Done);
        assert_eq!(tool.duration_ms, 42);
        assert!(tool.output.contains("b.txt"));
    }

    #[test]
    fn renders_rows_and_expansion() {
        let mut conv = Conversation::default();
        conv.apply(&json!({
            "type": "message_end",
            "message": {"role": "user", "content": "hi"}
        }));
        assert_eq!(conv.rows(), 1);
        assert!(conv.toggle_expanded("0:user"));
        assert!(conv.is_expanded("0:user"));
    }

    #[test]
    fn encodes_session_directories() {
        assert_eq!(
            encode_session_dir(r"E:\dsh_workspace\pi-gpui"),
            "--E--dsh_workspace-pi-gpui--"
        );
    }

    #[test]
    fn extracts_session_titles() {
        assert_eq!(
            session_title_from_line(r#"{"type":"session_info","name":"My thread"}"#),
            Some((false, "My thread".to_string()))
        );
        assert_eq!(
            session_title_from_line(
                r#"{"type":"message","message":{"role":"user","content":"fix the build please"}}"#
            ),
            Some((true, "fix the build please".to_string()))
        );
        assert_eq!(session_title_from_line("{\"type\":\"model_change\"}"), None);
    }

    #[test]
    fn formats_tokens_and_costs() {
        assert_eq!(format_tokens(999), "999");
        assert_eq!(format_tokens(12_500), "12.5k");
        assert_eq!(format_tokens(3_000_000), "3.0m");
        assert_eq!(format_cost(0.0), "$0.0000");
        assert_eq!(format_cost(1.234), "$1.23");
        assert_eq!(format_cost(0.0123), "$0.012");
    }

    #[test]
    fn computes_context_percentage() {
        let stats = Stats::from_value(&json!({
            "userMessages": 2,
            "assistantMessages": 3,
            "toolCalls": 1,
            "tokens": {"input": 100, "output": 50, "cacheRead": 25, "cacheWrite": 0, "total": 175},
            "cost": 0.5,
            "contextUsage": {"tokens": 5000, "contextWindow": 200000, "percent": 2.5}
        }));
        assert_eq!(stats.user_messages, 2);
        assert_eq!(stats.tool_calls, 1);
        assert!((stats.percent() - 2.5).abs() < 1e-9);
    }

    #[test]
    fn parses_bash_and_custom_entries() {
        let bash = Msg::from_value(
            &json!({"role": "bashExecution", "command": "ls", "output": "a", "exitCode": 0}),
            "b1".into(),
        );
        assert_eq!(bash.role, Role::Bash);
        assert_eq!(bash.label, "ls");

        let custom = Msg::from_value(
            &json!({"role": "custom", "customType": "note", "content": "kept"}),
            "c1".into(),
        );
        assert_eq!(custom.role, Role::Custom);
        assert_eq!(custom.text(), "kept");
    }

    #[test]
    fn parses_compaction_summary_message() {
        let msg = Msg::from_value(
            &json!({
                "role": "compactionSummary",
                "summary": "## Goal\nRead the docs.",
                "tokensBefore": 6600
            }),
            "s1".into(),
        );
        assert_eq!(msg.role, Role::Compaction);
        assert_eq!(msg.label, "6.6k tokens summarized");
        assert_eq!(msg.text(), "## Goal\nRead the docs.");
    }

    #[test]
    fn parses_manual_compaction_lifecycle() {
        let start = parse_compaction(&json!({"type": "compaction_start", "reason": "manual"}))
            .expect("start event");
        assert_eq!(start.phase, CompactionPhase::Start);
        assert_eq!(start.kind, CompactionKind::Manual);
        assert!(!start.is_auto());

        let end = parse_compaction(&json!({
            "type": "compaction_end",
            "reason": "manual",
            "result": {"tokensBefore": 150000, "estimatedTokensAfter": 32000}
        }))
        .expect("end event");
        assert_eq!(end.phase, CompactionPhase::End);
        assert_eq!(end.tokens_before, 150000);
        assert_eq!(end.tokens_after, 32000);
        assert_eq!(end.label(), "Compaction");
        assert!(end.error.is_none());
    }

    #[test]
    fn maps_threshold_and_overflow_compaction_to_auto() {
        for reason in ["threshold", "overflow"] {
            let event = parse_compaction(&json!({"type": "compaction_start", "reason": reason}))
                .expect("start event");
            assert_eq!(event.kind, CompactionKind::Auto);
            assert_eq!(event.label(), "Auto-compaction");
        }
    }

    #[test]
    fn accepts_auto_compaction_event_spelling() {
        let start = parse_compaction(&json!({"type": "auto_compaction_start"})).expect("start");
        assert_eq!(start.kind, CompactionKind::Auto);
        assert_eq!(start.phase, CompactionPhase::Start);

        let end = parse_compaction(&json!({
            "type": "auto_compaction_end",
            "aborted": true,
            "errorMessage": "boom"
        }))
        .expect("end");
        assert_eq!(end.phase, CompactionPhase::End);
        assert!(end.aborted);
        assert_eq!(end.error.as_deref(), Some("boom"));
    }

    #[test]
    fn ignores_unrelated_events_when_parsing_compaction() {
        assert!(parse_compaction(&json!({"type": "agent_start"})).is_none());
        assert!(parse_compaction(&json!({})).is_none());
    }

    #[test]
    fn extension_cancel_payload_matches_pi_protocol() {
        let payload = extension_cancel_payload("req-7");
        assert_eq!(payload["type"], "extension_ui_response");
        assert_eq!(payload["id"], "req-7");
        assert_eq!(payload["cancelled"], true);
        // pi reads one JSON object per line.
        assert!(!payload.to_string().contains(char::from(10)));
    }

    #[test]
    fn recognizes_skill_commands_and_their_paths() {
        let info = CmdInfo::from_value(&json!({
            "name": "skill:gpui-kit",
            "description": "desktop apps",
            "source": "skill",
            "sourceInfo": {
                "path": "C:\\Users\\me\\.agents\\skills\\gpui-kit\\SKILL.md",
                "source": "auto",
                "scope": "user",
                "origin": "top-level"
            }
        }));
        assert!(info.is_skill());
        assert_eq!(info.skill_name(), "gpui-kit");
        assert_eq!(info.scope, "user");
        assert!(info.path.ends_with("SKILL.md"));

        let plain = CmdInfo::from_value(&json!({"name": "review", "source": "prompt"}));
        assert!(!plain.is_skill());
        assert_eq!(plain.skill_name(), "review");
    }

    #[test]
    fn discovers_project_skills_on_disk() {
        let name = format!("pi-gpui-test-skill-{}", std::process::id());
        let root = std::env::temp_dir().join(&name);
        let skill_dir = root.join(".agents").join("skills").join(&name);
        std::fs::create_dir_all(&skill_dir).expect("create skill dir");
        let skill_file = skill_dir.join("SKILL.md");
        std::fs::write(
            &skill_file,
            format!("---\nname: {name}\ndescription: test\n---\n# Test skill\n"),
        )
        .expect("write skill");

        let found = scan_skills(&root.display().to_string());
        let skill = found
            .iter()
            .find(|skill| skill.name == name)
            .expect("project skill discovered");
        assert_eq!(skill.scope, "project");
        assert_eq!(skill.path, skill_file.display().to_string());

        let body = skill_doc(&skill.path);
        assert!(body.starts_with("# Test skill"));
        assert!(!body.contains("description: test"));

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn skill_doc_reports_missing_files() {
        let missing = std::env::temp_dir()
            .join("pi-gpui-no-such-skill")
            .join("SKILL.md");
        let text = skill_doc(&missing.display().to_string());
        assert!(text.starts_with("Could not read"));
    }

    #[test]
    fn agent_dir_honors_override() {
        // The helper reads the environment, so only assert the shape it returns.
        if let Some(dir) = pi_agent_dir() {
            let text = dir.display().to_string();
            assert!(text.ends_with("agent") || std::env::var("PI_CODING_AGENT_DIR").is_ok());
        }
    }
}

#[cfg(test)]
mod frontmatter_tests {
    use super::strip_frontmatter;

    #[test]
    fn drops_yaml_header() {
        let text = "---\nname: demo\n---\n# Title\n\nBody";
        assert_eq!(strip_frontmatter(text), "# Title\n\nBody");
    }

    #[test]
    fn keeps_body_without_header() {
        assert_eq!(strip_frontmatter("# Title"), "# Title");
    }
}
