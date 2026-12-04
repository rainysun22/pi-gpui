//! Parsed output of the few pi CLI commands the protocol has no RPC for.
//!
//! Everything here is plain data: the app runs the commands (see
//! `src/cli.rs`), and these parsers turn their output into what the About
//! dialog and the sidebar show.

use serde_json::Value;

use super::{s, u};

/// MCP server state as `pi mcp list --json` reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct McpStatus {
    pub name: String,
    /// `user`, `project`, `extension` …
    pub scope: String,
    /// `connected`, `failed`, `idle` …
    pub state: String,
    pub tools: usize,
    pub error: String,
}

impl McpStatus {
    pub(crate) fn from_value(v: &Value) -> Self {
        Self {
            name: s(v, "name"),
            scope: s(v, "scope"),
            state: s(v, "state"),
            tools: v
                .get("tools")
                .and_then(|tools| tools.as_array())
                .map(|tools| tools.len())
                .unwrap_or(0),
            error: s(v, "error"),
        }
    }

    /// `connected · 3 tools`, `failed: …`, or the bare state.
    pub(crate) fn detail(&self) -> String {
        if !self.error.is_empty() {
            return format!("{state}: {error}", state = self.state, error = self.error);
        }
        if self.tools > 0 {
            return format!("{} · {} tool(s)", self.state, self.tools);
        }
        self.state.clone()
    }
}

/// One provider's credential state, from `pi auth check --provider <p> --json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AuthStatus {
    pub provider: String,
    /// `status == "ready"`.
    pub ready: bool,
    /// `reason` when not ready, the credential kind when ready.
    pub detail: String,
}

impl AuthStatus {
    pub(crate) fn from_value(provider: &str, v: &Value) -> Self {
        let status = s(v, "status");
        let mut detail = s(v, "reason");
        if detail.is_empty() {
            detail = s(v, "authType");
        }
        if detail.is_empty() {
            detail = status.clone();
        }
        Self {
            provider: if provider.is_empty() {
                s(v, "provider")
            } else {
                provider.to_string()
            },
            ready: status == "ready",
            detail,
        }
    }
}

/// Everything only the CLI can answer, plus the state of the probe itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CliFacts {
    pub version: Option<String>,
    pub mcp: Vec<McpStatus>,
    pub auth: Vec<AuthStatus>,
    /// Non-empty when every probe failed, e.g. the binary is not runnable.
    pub error: String,
}

/// `pi --version` prints the bare version (`1.7.0`).
pub(crate) fn parse_version(stdout: &str) -> Option<String> {
    let line = stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let line = line.strip_prefix("pi ").unwrap_or(line);
    (!line.is_empty()).then(|| line.to_string())
}

/// `pi mcp list --json` prints `{"servers":[…],"errors":[…]}`.
pub(crate) fn parse_mcp(stdout: &str) -> Vec<McpStatus> {
    let Ok(value) = serde_json::from_str::<Value>(stdout.trim()) else {
        return Vec::new();
    };
    value
        .get("servers")
        .and_then(|servers| servers.as_array())
        .map(|servers| servers.iter().map(McpStatus::from_value).collect())
        .unwrap_or_default()
}

/// `pi auth check … --json`, whose exit code is non-zero when not ready even
/// though the JSON is on stdout.
pub(crate) fn parse_auth(provider: &str, stdout: &str) -> Option<AuthStatus> {
    let value: Value = serde_json::from_str(stdout.trim()).ok()?;
    (!s(&value, "status").is_empty()).then(|| AuthStatus::from_value(provider, &value))
}

/// Number of `errors` entries `pi mcp list --json` reported.
pub(crate) fn mcp_errors(stdout: &str) -> usize {
    serde_json::from_str::<Value>(stdout.trim())
        .ok()
        .and_then(|value| {
            value
                .get("errors")
                .and_then(|errors| errors.as_array())
                .map(|errors| errors.len())
        })
        .unwrap_or(0)
}

/// `u()` on the CLI JSON is occasionally handy for diagnostics.
#[allow(dead_code)]
pub(crate) fn count(v: &Value, key: &str) -> u64 {
    u(v, key)
}
