//! Runs the pi CLI commands the RPC protocol has no equivalent for.
//!
//! pi exposes its version, MCP connection state and per-provider credentials
//! only through the CLI (docs/cli.md "MCP commands", "Credential commands"), and
//! those documents say they are meant to be run outside a session — so the
//! client runs them itself instead of reading pi's config files.

use std::thread;

use crate::model::{self, CliFacts};
use crate::rpc;

/// Providers probed with `pi auth check`. Bounded so one dialog refresh cannot
/// fan out into an unbounded number of processes.
const MAX_AUTH_PROBES: usize = 8;

/// Run every probe and return what succeeded. Blocking: call from a worker
/// thread, never from the UI thread.
pub(crate) fn collect(program: &str, cwd: &str, providers: &[String]) -> CliFacts {
    let mut facts = CliFacts::default();
    let mut first_error: Option<String> = None;

    match rpc::run_once(program, &["--version"], cwd) {
        Ok(output) => {
            facts.version = model::parse_version(&String::from_utf8_lossy(&output.stdout))
        }
        Err(error) => {
            first_error.get_or_insert_with(|| format!("--version: {error}"));
        }
    }

    match rpc::run_once(program, &["mcp", "list", "--json"], cwd) {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            facts.mcp = model::parse_mcp(&stdout);
            if facts.mcp.is_empty() && model::mcp_errors(&stdout) > 0 {
                facts.error = format!(
                    "pi mcp list reported {} error(s)",
                    model::mcp_errors(&stdout)
                );
            }
        }
        Err(error) => {
            first_error.get_or_insert_with(|| format!("mcp list: {error}"));
        }
    }

    let mut seen: Vec<&str> = Vec::new();
    for provider in providers {
        let provider = provider.trim();
        if provider.is_empty() || seen.contains(&provider) || seen.len() >= MAX_AUTH_PROBES {
            continue;
        }
        seen.push(provider);
        let args = ["auth", "check", "--provider", provider, "--json"];
        // A non-zero exit only means "not ready"; the JSON is still on stdout.
        if let Ok(output) = rpc::run_once(program, &args, cwd) {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(status) = model::parse_auth(provider, &stdout) {
                facts.auth.push(status);
            }
        }
    }

    if facts.version.is_none()
        && facts.mcp.is_empty()
        && facts.auth.is_empty()
        && let Some(error) = first_error
    {
        facts.error = error;
    }
    facts
}

/// Run `collect` on a worker thread and hand the result back through a
/// one-shot channel, so the caller can await it without blocking the UI.
pub(crate) fn collect_async(
    program: String,
    cwd: String,
    providers: Vec<String>,
) -> futures::channel::oneshot::Receiver<CliFacts> {
    let (sender, receiver) = futures::channel::oneshot::channel();
    thread::spawn(move || {
        let facts = collect(&program, &cwd, &providers);
        let _ = sender.send(facts);
    });
    receiver
}
