//! Session files on disk: discovery, grouping by project and titles.

use super::*;

// ---------------------------------------------------------------- sessions

#[derive(Clone, Debug, Default)]
pub(crate) struct SessionRef {
    pub path: String,
    pub title: String,
    pub modified: u64,
}

pub(crate) fn sessions_root() -> Option<std::path::PathBuf> {
    pi_agent_dir().map(|agent| agent.join("sessions"))
}

/// Pi stores sessions under a directory derived from the cwd:
/// `E:\dsh_workspace\pi-gpui` -> `--E--dsh_workspace-pi-gpui--`.
pub(crate) fn encode_session_dir(cwd: &str) -> String {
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

pub(crate) fn session_title_from_line(line: &str) -> Option<(bool, String)> {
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
pub(crate) struct ProjectSessions {
    pub label: String,
    pub cwd: String,
    pub sessions: Vec<SessionRef>,
}

pub(crate) fn session_cwd(path: &std::path::Path) -> Option<String> {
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

pub(crate) fn basename(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

/// Scan every project directory under the sessions root.
pub(crate) fn scan_all_sessions(projects_limit: usize, per_project: usize) -> Vec<ProjectSessions> {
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

pub(crate) fn scan_sessions(cwd: &str) -> Vec<SessionRef> {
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

pub(crate) fn session_ref_for(path: &std::path::Path, modified: u64) -> SessionRef {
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

pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
