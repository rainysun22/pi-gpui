//! The live transcript: streaming merge, tool-execution folding and history
//! loading.

use super::*;

// ---------------------------------------------------------------- conversation

#[derive(Default)]
pub(crate) struct Conversation {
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
                if role == "system" {
                    // The system prompt is diagnostics, not conversation; the
                    // reloaded view (`load`) drops it too, so drop it live as
                    // well instead of showing a card that vanishes on refresh.
                    return false;
                }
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

pub(crate) fn find_tool_in_msg<'a>(msg: &'a mut Msg, id: &str) -> Option<&'a mut ToolCall> {
    msg.blocks.iter_mut().find_map(|block| match block {
        Block::Tool(tc) if tc.id == id && !id.is_empty() => Some(tc),
        _ => None,
    })
}

pub(crate) fn find_tool_in<'a>(messages: &'a mut [Msg], id: &str) -> Option<&'a mut ToolCall> {
    for msg in messages.iter_mut().rev() {
        if let Some(tc) = find_tool_in_msg(msg, id) {
            return Some(tc);
        }
    }
    None
}
