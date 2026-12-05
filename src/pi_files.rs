//! Read-only view of pi's on-disk configuration.
//!
//! Everything here reads files pi itself owns — `settings.json`, the project
//! `.pi/settings.json`, `models.json` and `trust.json` — and reports what they
//! say. The client never merges them into a "runtime value", never writes
//! them, and never reads credentials: model entries are reduced to provider,
//! endpoint, api style and model ids, and `apiKey` is dropped on the way in.
//!
//! Paths mirror pi 1.7.0: `<agentDir>` is `PI_CODING_AGENT_DIR` or
//! `~/.pi/agent`; the session store is `PI_CODING_AGENT_SESSION_DIR`, else
//! the global `sessionDir`, else `<agentDir>/sessions`. Trust lives in
//! `<agentDir>/trust.json` as a flat `{ "<canonical cwd>": true | false }`.

use std::path::{Path, PathBuf};

use serde_json::Value;

pub(crate) const AGENT_DIR_ENV: &str = "PI_CODING_AGENT_DIR";
pub(crate) const SESSION_DIR_ENV: &str = "PI_CODING_AGENT_SESSION_DIR";
pub(crate) const APPROVE_ENV: &str = "PI_GPUI_APPROVE_PROJECT";

/// Settings keys pi documents, in the order a settings page should show them.
const SETTING_ORDER: &[&str] = &[
    "defaultProvider",
    "defaultModel",
    "defaultThinkingLevel",
    "steeringMode",
    "followUpMode",
    "defaultProjectTrust",
    "sessionDir",
    "tools",
    "compaction",
    "packages",
];

// --------------------------------------------------------------------- paths

pub(crate) fn home_dir() -> Option<PathBuf> {
    crate::rpc::home_dir()
}

pub(crate) fn expand_tilde(text: &str) -> PathBuf {
    if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\"))
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(text)
}

/// `<agentDir>` for an explicit environment value and home directory.
pub(crate) fn agent_dir_from(env: Option<&str>, home: Option<&Path>) -> PathBuf {
    if let Some(configured) = env.map(str::trim).filter(|value| !value.is_empty()) {
        return expand_tilde(configured);
    }
    match home {
        Some(home) => home.join(".pi").join("agent"),
        None => PathBuf::from(".pi").join("agent"),
    }
}

pub(crate) fn agent_dir() -> PathBuf {
    let from_env = std::env::var(AGENT_DIR_ENV).ok();
    agent_dir_from(from_env.as_deref(), home_dir().as_deref())
}

/// Session store for an agent directory, honoring the environment override and
/// the global `sessionDir` setting (pi's own precedence).
pub(crate) fn sessions_root_for(
    agent: &Path,
    env: Option<&str>,
    global: Option<&Value>,
) -> PathBuf {
    if let Some(configured) = env.map(str::trim).filter(|value| !value.is_empty()) {
        return expand_tilde(configured);
    }
    if let Some(configured) = global
        .and_then(|value| value.get("sessionDir"))
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return expand_tilde(configured);
    }
    agent.join("sessions")
}

/// A one-shot approval passed at launch. Not persistent trust.
pub(crate) fn launch_approval() -> Option<bool> {
    match std::env::var(APPROVE_ENV).ok()?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

// --------------------------------------------------------------------- files

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FileState {
    Missing,
    Unreadable(String),
    Loaded(Value),
}

/// One JSON file, exactly as it is on disk.
#[derive(Clone, Debug)]
pub(crate) struct SettingsFile {
    pub path: PathBuf,
    pub state: FileState,
}

impl SettingsFile {
    pub(crate) fn read(path: PathBuf) -> Self {
        let state = match std::fs::read_to_string(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => FileState::Missing,
            Err(error) => FileState::Unreadable(error.to_string()),
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(value) if value.is_object() => FileState::Loaded(value),
                Ok(_) => FileState::Unreadable("the file is not a JSON object".to_string()),
                Err(error) => FileState::Unreadable(format!("invalid JSON: {error}")),
            },
        };
        Self { path, state }
    }

    pub(crate) fn value(&self) -> Option<&Value> {
        match &self.state {
            FileState::Loaded(value) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn status(&self) -> String {
        match &self.state {
            FileState::Missing => "missing".to_string(),
            FileState::Unreadable(reason) => format!("unreadable ({reason})"),
            FileState::Loaded(value) => {
                format!(
                    "{} key(s)",
                    value.as_object().map(|map| map.len()).unwrap_or(0)
                )
            }
        }
    }

    /// Rows for the settings page: documented keys first, then the rest.
    pub(crate) fn rows(&self) -> Vec<(String, String)> {
        let Some(map) = self.value().and_then(|value| value.as_object()) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for key in SETTING_ORDER {
            if let Some(value) = map.get(*key) {
                rows.push((key.to_string(), describe(value)));
            }
        }
        let mut rest: Vec<&String> = map
            .keys()
            .filter(|key| !SETTING_ORDER.contains(&key.as_str()))
            .collect();
        rest.sort();
        for key in rest {
            rows.push((key.clone(), describe(&map[key])));
        }
        rows
    }

    /// Providers from a `models.json`, with every credential field dropped.
    pub(crate) fn providers(&self) -> Vec<Provider> {
        let Some(providers) = self
            .value()
            .and_then(|value| value.get("providers"))
            .and_then(|value| value.as_object())
        else {
            return Vec::new();
        };
        let mut names: Vec<&String> = providers.keys().collect();
        names.sort();
        names
            .into_iter()
            .map(|name| {
                let entry = &providers[name];
                let mut models: Vec<String> = entry
                    .get("models")
                    .and_then(|value| value.as_array())
                    .map(|models| {
                        models
                            .iter()
                            .filter_map(|model| model.get("id").and_then(|id| id.as_str()))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                models.sort();
                Provider {
                    name: name.clone(),
                    base_url: entry
                        .get("baseUrl")
                        .and_then(|value| value.as_str())
                        .map(str::to_string),
                    api: entry
                        .get("api")
                        .and_then(|value| value.as_str())
                        .map(str::to_string),
                    models,
                }
            })
            .collect()
    }
}

/// A provider entry with its secret-free fields only.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Provider {
    pub name: String,
    pub base_url: Option<String>,
    pub api: Option<String>,
    pub models: Vec<String>,
}

fn describe(value: &Value) -> String {
    let text = match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    clip(&text, 96)
}

pub(crate) fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut clipped: String = text.chars().take(limit).collect();
    clipped.push('…');
    clipped
}

// --------------------------------------------------------------------- trust

/// What pi's trust store says about a project.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TrustState {
    /// A record exists and says yes.
    Trusted { store: PathBuf, key: String },
    /// A record exists and says no.
    Untrusted { store: PathBuf, key: String },
    /// No usable record: missing file, invalid JSON, or no entry for the cwd.
    Unknown { store: PathBuf, reason: String },
}

impl TrustState {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            TrustState::Trusted { .. } => "trusted",
            TrustState::Untrusted { .. } => "not trusted",
            TrustState::Unknown { .. } => "unknown",
        }
    }

    pub(crate) fn detail(&self) -> String {
        match self {
            TrustState::Trusted { key, .. } => format!("recorded for {key}"),
            TrustState::Untrusted { key, .. } => format!("recorded against {key}"),
            TrustState::Unknown { reason, .. } => reason.clone(),
        }
    }

    pub(crate) fn trusted(&self) -> Option<bool> {
        match self {
            TrustState::Trusted { .. } => Some(true),
            TrustState::Untrusted { .. } => Some(false),
            TrustState::Unknown { .. } => None,
        }
    }
}

fn normalize(path: &str) -> String {
    let mut text = path.trim().replace('\\', "/");
    while text.len() > 1 && text.ends_with('/') {
        text.pop();
    }
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

/// Nearest trust entry at or above `cwd`, read from `store`.
pub(crate) fn trust_in(store: &Path, cwd: &Path) -> TrustState {
    let text = match std::fs::read_to_string(store) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return TrustState::Unknown {
                store: store.to_path_buf(),
                reason: "no trust.json yet — pi has never been asked".to_string(),
            };
        }
        Err(error) => {
            return TrustState::Unknown {
                store: store.to_path_buf(),
                reason: error.to_string(),
            };
        }
        Ok(text) => text,
    };
    let value: Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(error) => {
            return TrustState::Unknown {
                store: store.to_path_buf(),
                reason: format!("trust.json is invalid: {error}"),
            };
        }
    };
    let Some(map) = value.as_object() else {
        return TrustState::Unknown {
            store: store.to_path_buf(),
            reason: "trust.json is not a JSON object".to_string(),
        };
    };
    let mut entries: Vec<(String, Option<bool>)> = Vec::new();
    for (key, verdict) in map {
        let verdict = match verdict {
            Value::Bool(flag) => Some(*flag),
            Value::Null => None,
            _ => {
                return TrustState::Unknown {
                    store: store.to_path_buf(),
                    reason: format!("trust.json entry {key} is not true/false/null"),
                };
            }
        };
        entries.push((normalize(key), verdict));
    }
    let start = normalize(&cwd.to_string_lossy());
    let mut candidate = start.clone();
    loop {
        if let Some((key, verdict)) = entries.iter().find(|(entry, _)| *entry == candidate) {
            return match verdict {
                Some(true) => TrustState::Trusted {
                    store: store.to_path_buf(),
                    key: key.clone(),
                },
                Some(false) => TrustState::Untrusted {
                    store: store.to_path_buf(),
                    key: key.clone(),
                },
                None => TrustState::Unknown {
                    store: store.to_path_buf(),
                    reason: format!("an entry for {key} exists but records no decision"),
                },
            };
        }
        let Some(parent) = Path::new(&candidate).parent() else {
            break;
        };
        let parent = normalize(&parent.to_string_lossy());
        if parent == candidate || parent.is_empty() {
            break;
        }
        candidate = parent;
    }
    TrustState::Unknown {
        store: store.to_path_buf(),
        reason: "no record for this project (pi would decide at startup)".to_string(),
    }
}

// ----------------------------------------------------------------- resources

/// A project resource pi only loads for a trusted project.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resource {
    pub label: &'static str,
    pub path: PathBuf,
    pub exists: bool,
}

/// Project-scoped resources pi gates behind trust (`trust-manager.js`).
pub(crate) fn resources(cwd: &Path) -> Vec<Resource> {
    let pi_dir = cwd.join(".pi");
    let named: [(&'static str, PathBuf); 8] = [
        ("settings.json", pi_dir.join("settings.json")),
        ("mcp.json", pi_dir.join("mcp.json")),
        ("extensions", pi_dir.join("extensions")),
        ("skills", pi_dir.join("skills")),
        ("prompts", pi_dir.join("prompts")),
        ("themes", pi_dir.join("themes")),
        ("SYSTEM.md", pi_dir.join("SYSTEM.md")),
        ("APPEND_SYSTEM.md", pi_dir.join("APPEND_SYSTEM.md")),
    ];
    let mut rows: Vec<Resource> = named
        .into_iter()
        .map(|(label, path)| Resource {
            label,
            exists: path.exists(),
            path,
        })
        .collect();
    if let Some(path) = agent_skills_dir(cwd) {
        rows.push(Resource {
            label: ".agents/skills",
            exists: true,
            path,
        });
    }
    rows
}

/// Our cwd or an ancestor carries `.agents/skills` (same walk as pi).
fn agent_skills_dir(cwd: &Path) -> Option<PathBuf> {
    for ancestor in cwd.ancestors() {
        let candidate = ancestor.join(".agents").join("skills");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

// ---------------------------------------------------------------- aggregate

/// Everything the settings page shows about pi, read once per refresh.
#[derive(Clone, Debug, Default)]
pub(crate) struct PiConfig {
    pub agent: PathBuf,
    pub sessions: PathBuf,
    pub global: Option<SettingsFile>,
    pub project: Option<SettingsFile>,
    pub models: Option<SettingsFile>,
    pub trust: Option<TrustState>,
    pub resources: Vec<Resource>,
    pub approval: Option<bool>,
}

pub(crate) fn load(cwd: &Path) -> Result<PiConfig, String> {
    let agent = agent_dir();
    let global = SettingsFile::read(agent.join("settings.json"));
    let sessions = sessions_root_for(
        &agent,
        std::env::var(SESSION_DIR_ENV).ok().as_deref(),
        global.value(),
    );
    let project = SettingsFile::read(cwd.join(".pi").join("settings.json"));
    let models = SettingsFile::read(agent.join("models.json"));
    let trust = trust_in(&agent.join("trust.json"), cwd);
    Ok(PiConfig {
        agent,
        sessions,
        global: Some(global),
        project: Some(project),
        models: Some(models),
        trust: Some(trust),
        resources: resources(cwd),
        approval: launch_approval(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "pi-config-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn resolves_paths_the_way_pi_does() {
        let home = PathBuf::from("/home/u");
        assert_eq!(
            agent_dir_from(None, Some(&home)),
            PathBuf::from("/home/u/.pi/agent")
        );
        assert_eq!(
            agent_dir_from(Some("/tmp/agent"), Some(&home)),
            PathBuf::from("/tmp/agent")
        );
        let agent = PathBuf::from("/a");
        assert_eq!(
            sessions_root_for(&agent, None, None),
            PathBuf::from("/a/sessions")
        );
        assert_eq!(
            sessions_root_for(&agent, None, Some(&serde_json::json!({"sessionDir": "/s"}))),
            PathBuf::from("/s")
        );
        assert_eq!(
            sessions_root_for(
                &agent,
                Some("/env"),
                Some(&serde_json::json!({"sessionDir": "/s"}))
            ),
            PathBuf::from("/env")
        );
    }

    #[test]
    fn trust_uses_the_nearest_record_and_never_guesses() {
        let root = scratch("trust");
        let store = root.join("trust.json");
        std::fs::write(
            &store,
            serde_json::json!({
                "/work": true,
                "/work/secret": false,
                "/pending": null
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(
            trust_in(&store, &PathBuf::from("/work")).trusted(),
            Some(true)
        );
        assert_eq!(
            trust_in(&store, &PathBuf::from("/work/secret/proj")).trusted(),
            Some(false)
        );
        assert_eq!(
            trust_in(&store, &PathBuf::from("/elsewhere")).trusted(),
            None
        );
        assert_eq!(trust_in(&store, &PathBuf::from("/pending")).trusted(), None);
        assert_eq!(
            trust_in(&root.join("absent.json"), &PathBuf::from("/work")).trusted(),
            None
        );
        std::fs::write(&store, "{").unwrap();
        assert!(matches!(
            trust_in(&store, &PathBuf::from("/work")),
            TrustState::Unknown { .. }
        ));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn settings_rows_put_documented_keys_first_and_read_nothing_secret() {
        let root = scratch("settings");
        let models = root.join("models.json");
        std::fs::write(
            &models,
            serde_json::json!({
                "providers": {
                    "custom": {
                        "baseUrl": "http://localhost:8080",
                        "api": "openai-completions",
                        "apiKey": "sk-should-never-surface",
                        "models": [{"id": "big"}, {"id": "small"}]
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        let file = SettingsFile::read(models.clone());
        let providers = file.providers();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].name, "custom");
        assert_eq!(providers[0].models, vec!["big", "small"]);
        assert!(!format!("{:?}", providers).contains("sk-should"));

        let settings = root.join("settings.json");
        std::fs::write(
            &settings,
            serde_json::json!({
                "zeta": 1,
                "defaultModel": "sonnet",
                "defaultProvider": "anthropic",
                "compaction": {"threshold": 0.8}
            })
            .to_string(),
        )
        .unwrap();
        let rows = SettingsFile::read(settings).rows();
        let keys: Vec<&str> = rows.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(
            keys,
            vec!["defaultProvider", "defaultModel", "compaction", "zeta"]
        );
        assert_eq!(rows[2].1, r#"{"threshold":0.8}"#);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn unreadable_files_degrade_instead_of_failing() {
        let root = scratch("broken");
        let file = root.join("settings.json");
        std::fs::write(&file, "[]").unwrap();
        let settings = SettingsFile::read(file.clone());
        assert!(settings.rows().is_empty());
        assert!(settings.status().starts_with("unreadable"));
        std::fs::write(&file, "{oops").unwrap();
        assert!(SettingsFile::read(file).status().starts_with("unreadable"));
        std::fs::remove_dir_all(&root).ok();
    }
}

// ------------------------------------------------------------------- facts

/// Everything one background scan produces for the settings page and sidebar.
#[derive(Clone, Debug, Default)]
pub(crate) struct Facts {
    pub config: Option<PiConfig>,
    pub error: Option<String>,
    pub index: crate::session_index::Index,
    pub version: Option<String>,
}

/// Scan pi's files on a worker thread. The UI never blocks on the disk.
pub(crate) fn load_async(
    program: String,
    cwd: PathBuf,
) -> futures::channel::oneshot::Receiver<Facts> {
    let (sender, receiver) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let (config, error) = match load(&cwd) {
            Ok(config) => (Some(config), None),
            Err(error) => (None, Some(error)),
        };
        let root = match &config {
            Some(config) => config.sessions.clone(),
            None => agent_dir().join("sessions"),
        };
        let index = crate::session_index::scan(&root);
        let version = crate::rpc::run_once(&program, &["--version"], &cwd.display().to_string())
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .next()
                    .map(|line| line.trim().trim_start_matches("pi ").to_string())
                    .filter(|line| !line.is_empty())
            });
        let _ = sender.send(Facts {
            config,
            error,
            index,
            version,
        });
    });
    receiver
}
