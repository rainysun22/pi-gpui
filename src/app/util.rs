//! Small view helpers shared by the panes, cards and dialogs.

use super::*;

// ---------------------------------------------------------------- helpers

pub(super) fn string_list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn truncate(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}…")
}

pub(super) fn tool_icon(name: &str) -> IconName {
    match name {
        "bash" | "shell" => IconName::Terminal,
        "read" => IconName::FileText,
        "edit" | "write" | "apply_patch" => IconName::FilePen,
        "grep" | "search" | "web_search" | "source_check" => IconName::Search,
        "find" | "glob" | "ls" => IconName::FolderOpen,
        "fetch" | "fetch_content" => IconName::Download,
        "task" | "agent" => IconName::Bot,
        "todo" | "todo_write" => IconName::CircleCheck,
        _ => IconName::Wrench,
    }
}

pub(super) fn entry_icon(kind: &str) -> IconName {
    match kind {
        "message" => IconName::MessageSquare,
        "compaction" | "branch_summary" => IconName::Layers,
        "model_change" => IconName::Cpu,
        "thinking_level_change" => IconName::Brain,
        "session_info" => IconName::Info,
        "label" => IconName::Tag,
        _ => IconName::Circle,
    }
}

pub(super) fn entry_label(entry: &Value) -> String {
    match model::s(entry, "type").as_str() {
        "message" => {
            let message = entry.get("message").cloned().unwrap_or(Value::Null);
            let role = model::s(&message, "role");
            let mut preview = String::new();
            match message.get("content") {
                Some(Value::String(text)) => preview = truncate(text, 80),
                Some(Value::Array(items)) => {
                    for item in items {
                        if model::s(item, "type") == "text" {
                            preview = truncate(&model::s(item, "text"), 80);
                            break;
                        }
                    }
                }
                _ => {}
            }
            if preview.is_empty() {
                role
            } else {
                format!("{role}: {preview}")
            }
        }
        "compaction" => "compaction summary".to_string(),
        "branch_summary" => "branch summary".to_string(),
        "model_change" => format!("model → {}", model::s(entry, "modelId")),
        "thinking_level_change" => format!("thinking → {}", model::s(entry, "thinkingLevel")),
        "session_info" => format!("session → {}", model::s(entry, "name")),
        "label" => model::s(entry, "label"),
        other => other.to_string(),
    }
}

/// Copy the clipboard image to a temporary PNG and return its bytes.
#[cfg(target_os = "windows")]
pub(super) fn read_clipboard_png() -> Option<Vec<u8>> {
    let path = std::env::temp_dir().join("pi-gpui-clipboard.png");
    let _ = std::fs::remove_file(&path);
    let target = path.display().to_string().replace(char::from(92), "/");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms;         Add-Type -AssemblyName System.Drawing;         $img=[System.Windows.Forms.Clipboard]::GetImage();         if ($img -ne $null) {{ $img.Save('{target}', [System.Drawing.Imaging.ImageFormat]::Png); $img.Dispose(); 'ok' }}"
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script])
        .output()
        .ok()?;
    if !String::from_utf8_lossy(&output.stdout).contains("ok") {
        return None;
    }
    std::fs::read(&path).ok()
}

#[cfg(not(target_os = "windows"))]
pub(super) fn read_clipboard_png() -> Option<Vec<u8>> {
    None
}

/// Condense one `get_entries` entry into a display row.
pub(super) fn entry_row(value: &Value) -> EntryRow {
    let kind = model::s(value, "type");
    let preview = if let Some(message) = value.get("message") {
        let id = model::s(value, "id");
        let msg = Msg::from_value(message, id);
        let text = msg.text().replace(char::from(10), " ");
        format!("{}: {}", msg.role.label(), truncate(&text, 90))
    } else if let Some(custom) = value.get("customType").and_then(|v| v.as_str()) {
        format!("{custom}  {}", truncate(&model::s(value, "summary"), 70))
    } else if let Some(summary) = value.get("summary").and_then(|v| v.as_str()) {
        truncate(summary, 100)
    } else if value.get("provider").is_some() {
        format!(
            "{} / {}",
            model::s(value, "provider"),
            model::s(value, "modelId")
        )
    } else {
        model::s(value, "name")
    };
    EntryRow {
        id: model::s(value, "id"),
        kind,
        preview,
    }
}

pub(super) fn flatten_tree(nodes: &[Value], depth: usize, out: &mut Vec<EntryInfo>) {
    for node in nodes {
        let entry = node.get("entry").cloned().unwrap_or(Value::Null);
        out.push(EntryInfo {
            id: model::s(&entry, "id"),
            kind: model::s(&entry, "type"),
            label: entry_label(&entry),
            depth,
        });
        if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
            flatten_tree(children, depth + 1, out);
        }
    }
}

pub(super) fn field_row(theme: &Theme, label: &str, value: String) -> Div {
    h_flex()
        .w_full()
        .gap_2()
        .py_0p5()
        .child(
            div()
                .w(px(84.))
                .flex_shrink_0()
                .truncate()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .font_medium()
                .text_color(theme.foreground)
                .child(value),
        )
}

pub(super) fn divider(theme: &Theme) -> Div {
    div().border_t_1().border_color(theme.border).pt_1()
}

pub(super) fn on_off(value: bool) -> String {
    if value { "on" } else { "off" }.to_string()
}

pub(super) fn dash(value: &str) -> String {
    if value.is_empty() {
        "-".to_string()
    } else {
        value.to_string()
    }
}

pub(super) fn load_image(path: &str) -> Result<(String, String), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Image path is required".into());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("Cannot read image: {error}"))?;
    let mime = match PathBuf::from(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => return Err("Unsupported image type (png, jpg, gif, webp)".into()),
    };
    Ok((mime.to_string(), rpc::base64(&bytes)))
}

#[allow(dead_code)]
pub(super) fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
