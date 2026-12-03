//! Read-only facts about the local pi install: version, settings, providers,
//! skills and SCM-adjacent skill discovery.

use super::*;

/// Local pi installation facts, read straight from disk.
#[derive(Default, Clone)]
pub(crate) struct RuntimeInfo {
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

pub(crate) fn pi_agent_dir() -> Option<std::path::PathBuf> {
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
pub(crate) struct SkillRef {
    pub name: String,
    pub path: String,
    pub scope: String,
}

/// Skills pi would discover for `cwd`: project dirs from the working directory up
/// to the repo root, then the user-level dirs. Project skills win on name clash.
pub(crate) fn scan_skills(cwd: &str) -> Vec<SkillRef> {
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

pub(crate) fn find_skill_files(dir: &std::path::Path, depth: usize) -> Vec<std::path::PathBuf> {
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

pub(crate) fn skill_name(path: &std::path::Path) -> String {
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

pub(crate) fn frontmatter_value(text: &str, key: &str) -> Option<String> {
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
pub(crate) fn runtime_info(cwd: &str) -> RuntimeInfo {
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
pub(crate) fn strip_frontmatter(text: &str) -> String {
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
pub(crate) fn skill_doc(path: &str) -> String {
    match std::fs::read_to_string(path) {
        Ok(text) if !text.trim().is_empty() => strip_frontmatter(&text),
        Ok(_) => format!("{path} is empty."),
        Err(error) => format!("Could not read {path}: {error}"),
    }
}
