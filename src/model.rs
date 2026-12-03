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

/// Extract human readable text from a tool result payload.
pub fn result_text(v: &Value) -> String {
    if let Some(text) = v.as_str() {
        return text.to_string();
    }
    if let Some(arr) = v.get("content").and_then(|c| c.as_array()) {
        let parts: Vec<String> = arr
            .iter()
            .filter_map(|c| match s(c, "type").as_str() {
                "text" => Some(s(c, "text")),
                "image" => Some(format!("[image {}]", s(c, "mimeType"))),
                _ => None,
            })
            .collect();
        if !parts.is_empty() {
            return parts.join("\n");
        }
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
}

impl CmdInfo {
    pub fn from_value(v: &Value) -> Self {
        Self {
            name: s(v, "name"),
            description: s(v, "description"),
            source: s(v, "source"),
        }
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
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    Some(std::path::PathBuf::from(home).join(".pi").join("agent"))
}

/// Read `~/.pi/agent` settings, installed releases and available skills.
pub fn runtime_info() -> RuntimeInfo {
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

    if let Ok(home) = std::env::var("USERPROFILE") {
        let skills = std::path::PathBuf::from(home)
            .join(".agents")
            .join("skills");
        if let Ok(entries) = std::fs::read_dir(&skills) {
            info.skills = entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().to_str().map(|n| n.to_string()))
                .collect();
            info.skills.sort();
        }
    }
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
pub fn skill_doc(name: &str) -> String {
    let Some(home) = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
    else {
        return "No home directory found.".to_string();
    };
    let path = std::path::PathBuf::from(home)
        .join(".agents")
        .join("skills")
        .join(name)
        .join("SKILL.md");
    match std::fs::read_to_string(&path) {
        Ok(text) if !text.trim().is_empty() => strip_frontmatter(&text),
        Ok(_) => format!("{} is empty.", path.display()),
        Err(error) => format!("Could not read {}: {error}", path.display()),
    }
}

fn sessions_root() -> Option<std::path::PathBuf> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    Some(
        std::path::PathBuf::from(home)
            .join(".pi")
            .join("agent")
            .join("sessions"),
    )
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
