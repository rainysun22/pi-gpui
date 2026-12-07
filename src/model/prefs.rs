//! GPUI-only preferences.
//!
//! These are the client's own settings — theme, panel layout, text size — kept
//! in `%APPDATA%\pi-gpui\settings.json` (or `$XDG_CONFIG_HOME/pi-gpui`). They
//! are deliberately separate from pi's configuration: pi's own `settings.json`
//! is read-only for us, and nothing here influences how pi runs.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::workspaces::ViewState;

const FILE_NAME: &str = "settings.json";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Prefs {
    /// `"dark"` or `"light"`.
    pub theme: String,
    pub show_sidebar: bool,
    pub show_inspector: bool,
    /// Base text size in px.
    pub font_size: f32,
    /// Monospace size in px, used by tool output and telemetry readouts.
    pub mono_font_size: f32,
    /// How the sidebar groups, orders, folds and filters sessions. This is a
    /// view state of the client, not something pi stores.
    pub workspace: ViewState,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            show_sidebar: true,
            show_inspector: true,
            font_size: 15.0,
            mono_font_size: 12.5,
            workspace: ViewState::default(),
        }
    }
}

impl Prefs {
    pub(crate) fn dark(&self) -> bool {
        self.theme != "light"
    }

    pub(crate) fn from_value(value: &Value) -> Self {
        let defaults = Self::default();
        let text = |key: &str, fallback: &str| {
            value
                .get(key)
                .and_then(|value| value.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| fallback.to_string())
        };
        let flag = |key: &str, fallback: bool| {
            value
                .get(key)
                .and_then(|value| value.as_bool())
                .unwrap_or(fallback)
        };
        let number = |key: &str, fallback: f32| {
            value
                .get(key)
                .and_then(|value| value.as_f64())
                .map(|value| value as f32)
                .filter(|value| (8.0..=32.0).contains(value))
                .unwrap_or(fallback)
        };
        Self {
            theme: text("theme", &defaults.theme),
            show_sidebar: flag("showSidebar", defaults.show_sidebar),
            show_inspector: flag("showInspector", defaults.show_inspector),
            font_size: number("fontSize", defaults.font_size),
            mono_font_size: number("monoFontSize", defaults.mono_font_size),
            workspace: value
                .get("workspace")
                .map(ViewState::from_value)
                .unwrap_or_default(),
        }
    }

    pub(crate) fn to_value(&self) -> Value {
        json!({
            "theme": self.theme,
            "showSidebar": self.show_sidebar,
            "showInspector": self.show_inspector,
            "fontSize": self.font_size,
            "monoFontSize": self.mono_font_size,
            "workspace": self.workspace.to_value(),
        })
    }

    pub(crate) fn load() -> Self {
        let Some(path) = path() else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Value>(&text)
            .map(|value| Self::from_value(&value))
            .unwrap_or_default()
    }

    pub(crate) fn save(&self) -> std::io::Result<()> {
        let path = path().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "no writable config directory")
        })?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(&self.to_value()).unwrap_or_default();
        std::fs::write(path, text)
    }
}

/// `%APPDATA%\pi-gpui`, `$XDG_CONFIG_HOME/pi-gpui`, or `~/.config/pi-gpui`.
pub(crate) fn dir() -> Option<PathBuf> {
    let env = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        env("APPDATA")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| crate::rpc::home_dir().map(|home| home.join(".config")))
    };
    Some(
        base.unwrap_or_else(|| Path::new(".").to_path_buf())
            .join("pi-gpui"),
    )
}

pub(crate) fn path() -> Option<PathBuf> {
    dir().map(|dir| dir.join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_dark_with_both_panels() {
        let prefs = Prefs::default();
        assert!(prefs.dark());
        assert!(prefs.show_sidebar && prefs.show_inspector);
    }

    #[test]
    fn reads_partial_files_and_rejects_absurd_sizes() {
        let prefs = Prefs::from_value(&json!({
            "theme": "light",
            "showSidebar": false,
            "fontSize": 200.0
        }));
        assert!(!prefs.dark());
        assert!(!prefs.show_sidebar);
        assert!(prefs.show_inspector);
        assert_eq!(prefs.font_size, Prefs::default().font_size);
        assert_eq!(Prefs::from_value(&json!({})), Prefs::default());
    }

    #[test]
    fn round_trips_through_json() {
        let prefs = Prefs {
            theme: "light".to_string(),
            show_sidebar: false,
            show_inspector: true,
            font_size: 17.0,
            mono_font_size: 13.0,
            workspace: ViewState {
                grouping: crate::model::Grouping::Flat,
                ..ViewState::default()
            },
        };
        assert_eq!(Prefs::from_value(&prefs.to_value()), prefs);
    }
}
