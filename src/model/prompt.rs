//! The entries pi's own editor lists above the prompt.
//!
//! `pi`'s TUI builds that list from its built-in slash commands, prompt
//! templates, extension commands and skills. Over RPC only the last three reach
//! the client (`get_commands`), so the built-ins are listed here with the
//! client-side action that stands in for them. Nothing in this module executes
//! anything: it is the data a menu renders, and the client decides what a
//! picked entry means.

use super::CmdInfo;

/// What picking a built-in entry does in the client.
///
/// Every variant maps to something the client can already do: an RPC command,
/// a dialog it owns, or a panel toggle. A TUI command with no client-side
/// counterpart is simply not in the list — a menu entry that cannot work would
/// be worse than a missing one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PromptAction {
    /// Start a fresh session (`new_session`).
    NewSession,
    /// Compact the context (`compact`, with the instructions dialog).
    Compact,
    /// Pick a model from `get_available_models`.
    PickModel,
    /// Pick a thinking level from `get_available_thinking_levels`.
    PickThinking,
    /// Rename the session (`set_session_name`).
    Rename,
    /// Open the settings dialog (pi's files, trust, client preferences).
    Settings,
    /// Open the session picker.
    Sessions,
    /// Open the session inspector tab.
    SessionInfo,
    /// Open the entry-tree inspector tab.
    Tree,
    /// Fork the session from an earlier user message.
    Fork,
    /// Clone the active branch into a new session.
    Clone,
    /// Write the conversation to an HTML file.
    ExportHtml,
    /// Read pi's state again.
    Refresh,
    /// Pick the directory pi runs in.
    Workdir,
    /// Toggle the session sidebar.
    Sidebar,
    /// Toggle the inspector.
    Inspector,
    /// Switch between the light and dark theme.
    Theme,
    /// Show the token and cost table.
    Stats,
    /// Drop pi's queued steering and follow-up messages.
    ClearQueue,
    /// Abort the running turn.
    Stop,
    /// Copy the last assistant reply.
    CopyLastReply,
}

/// One row of the menu above the prompt.
#[derive(Clone)]
pub(crate) struct PromptEntry {
    pub name: String,
    /// Argument shape, the way the TUI shows it (`<level>`, `<name>`).
    pub hint: &'static str,
    pub description: String,
    /// `pi` for built-ins the client stands in for, otherwise the source pi
    /// reported through `get_commands`.
    pub source: &'static str,
    /// `None` for pi's own commands: those run as a prompt, not locally.
    pub action: Option<PromptAction>,
}

impl PromptEntry {
    fn built_in(
        name: &'static str,
        hint: &'static str,
        description: &'static str,
        action: PromptAction,
    ) -> Self {
        Self {
            name: name.to_string(),
            hint,
            description: description.to_string(),
            source: "pi",
            action: Some(action),
        }
    }

    /// What the row shows next to the name.
    pub(crate) fn detail(&self) -> String {
        match (self.hint.is_empty(), self.description.is_empty()) {
            (true, true) => String::new(),
            (false, true) => self.hint.to_string(),
            (true, false) => self.description.to_string(),
            (false, false) => format!("{} — {}", self.hint, self.description),
        }
    }
}

/// The TUI's built-in commands, in the order `pi` lists them, minus the ones
/// with no client-side counterpart (`/import`, `/share`, `/bug`, `/login`,
/// `/logout`, `/scoped-models`, `/changelog`, `/hotkeys`, `/quit`).
pub(crate) fn builtins() -> Vec<PromptEntry> {
    use PromptAction::*;
    vec![
        PromptEntry::built_in("new", "", "Start a fresh session", NewSession),
        PromptEntry::built_in("model", "<provider/model>", "Select the model", PickModel),
        PromptEntry::built_in(
            "thinking",
            "<level>",
            "Set the thinking level",
            PickThinking,
        ),
        PromptEntry::built_in("compact", "[instructions]", "Compact the context", Compact),
        PromptEntry::built_in(
            "session",
            "",
            "Show this session's file and usage",
            SessionInfo,
        ),
        PromptEntry::built_in("resume", "", "Switch to another session", Sessions),
        PromptEntry::built_in("tree", "", "Browse the entry tree", Tree),
        PromptEntry::built_in("name", "<name>", "Rename this session", Rename),
        PromptEntry::built_in("fork", "", "Fork from an earlier message", Fork),
        PromptEntry::built_in("clone", "", "Clone the active branch", Clone),
        PromptEntry::built_in(
            "export",
            "",
            "Write the session to an HTML file",
            ExportHtml,
        ),
        PromptEntry::built_in("copy", "", "Copy the last reply", CopyLastReply),
        PromptEntry::built_in(
            "settings",
            "",
            "pi's files, trust and client preferences",
            Settings,
        ),
        PromptEntry::built_in("stats", "", "Tokens, cost and context", Stats),
        PromptEntry::built_in("cd", "<path>", "Run pi in another directory", Workdir),
        PromptEntry::built_in("sidebar", "", "Toggle the session sidebar", Sidebar),
        PromptEntry::built_in("inspector", "", "Toggle the inspector", Inspector),
        PromptEntry::built_in("theme", "", "Switch light and dark", Theme),
        PromptEntry::built_in("refresh", "", "Re-read pi's state", Refresh),
        PromptEntry::built_in("clear", "", "Drop queued messages", ClearQueue),
        PromptEntry::built_in("stop", "", "Abort the running turn", Stop),
    ]
}

/// pi's own commands (extensions, prompt templates, skills) as menu rows.
///
/// They stay `action: None`: pi executes them when the text is sent, so the
/// client only has to put `/<name>` in the prompt.
pub(crate) fn commands(commands: &[CmdInfo]) -> Vec<PromptEntry> {
    commands
        .iter()
        .map(|command| PromptEntry {
            name: command.name.clone(),
            hint: "",
            description: command.description.clone(),
            source: source_label(&command.source),
            action: None,
        })
        .collect()
}

/// `CmdInfo::source` is pi's own word (`extension`, `prompt`, `skill`).
fn source_label(source: &str) -> &'static str {
    match source {
        "extension" => "extension",
        "prompt" => "template",
        _ => "skill",
    }
}

/// Built-ins first, then pi's commands, so a name pi reports wins the run.
pub(crate) fn entries(commands: &[CmdInfo]) -> Vec<PromptEntry> {
    let mut all = builtins();
    all.extend(self::commands(commands));
    all
}

/// The query the menu filters on, when the prompt holds one.
///
/// Mirrors the TUI: the line, trimmed, starts with `/`, and the command name has
/// no whitespace yet. Anything else is an ordinary message.
pub(crate) fn query(text: &str) -> Option<&str> {
    let line = text.trim();
    let rest = line.strip_prefix('/')?;
    if rest.chars().any(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

/// The `@` mention being typed: the byte offset of the `@` and what follows it.
///
/// Mirrors the TUI: `@` has to start a token (start of the text or after
/// whitespace) and the token has no whitespace yet.
pub(crate) fn mention_query(text: &str) -> Option<(usize, String)> {
    let at = text.rfind('@')?;
    let starts_token = at == 0
        || text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace);
    if !starts_token {
        return None;
    }
    let rest = &text[at + 1..];
    if rest.chars().any(char::is_whitespace) {
        return None;
    }
    Some((at, rest.to_string()))
}

/// Entries whose name, hint or description contain every word of the query.
pub(crate) fn filter(entries: &[PromptEntry], query: &str) -> Vec<PromptEntry> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| word.to_lowercase())
        .collect();
    entries
        .iter()
        .filter(|entry| {
            let haystack =
                format!("{} {} {}", entry.name, entry.hint, entry.description).to_lowercase();
            words.iter().all(|word| haystack.contains(word))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(entries: &[PromptEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn lists_the_tui_commands_the_client_can_stand_in_for() {
        let entries = builtins();
        let listed = names(&entries);
        for name in ["new", "model", "thinking", "compact", "resume", "name"] {
            assert!(listed.contains(&name), "missing {name} in {listed:?}");
        }
        assert!(listed.contains(&"compact"));
        assert!(listed.contains(&"session"));
        // Commands the client cannot do are not offered at all.
        assert!(!listed.contains(&"login"));
        assert!(!listed.contains(&"share"));
        // Every built-in knows what to do when picked.
        assert!(entries.iter().all(|entry| entry.action.is_some()));
    }

    #[test]
    fn pi_commands_run_as_prompts_and_keep_their_source() {
        let commands = vec![
            CmdInfo {
                name: "pi-gpui:env".into(),
                description: "Report env".into(),
                source: "extension".into(),
                path: String::new(),
                scope: String::new(),
            },
            CmdInfo {
                name: "skill:commit".into(),
                description: "Write a commit".into(),
                source: "skill".into(),
                path: String::new(),
                scope: String::new(),
            },
        ];
        let listed = commands_entries(&commands);
        assert_eq!(names(&listed), ["pi-gpui:env", "skill:commit"]);
        assert!(listed.iter().all(|entry| entry.action.is_none()));
        assert_eq!(listed[0].source, "extension");
        assert_eq!(listed[1].source, "skill");
    }

    fn commands_entries(commands: &[CmdInfo]) -> Vec<PromptEntry> {
        super::commands(commands)
    }

    #[test]
    fn only_a_bare_slash_name_opens_the_menu() {
        assert_eq!(query("/"), Some(""));
        assert_eq!(query("/com"), Some("com"));
        assert_eq!(query("  /com  "), Some("com"));
        assert_eq!(query("/compact now"), None);
        assert_eq!(query("hello /com"), None);
        assert_eq!(query(""), None);
    }

    #[test]
    fn mentions_start_at_a_token_boundary() {
        assert_eq!(mention_query("@"), Some((0, String::new())));
        assert_eq!(mention_query("see @src/ma"), Some((4, "src/ma".into())));
        assert_eq!(mention_query("@src/ma "), None);
        assert_eq!(mention_query("mail@host"), None);
        assert_eq!(mention_query("no mention"), None);
    }

    #[test]
    fn filter_matches_every_word_against_the_row() {
        let entries = builtins();
        let compact = filter(&entries, "comp");
        assert_eq!(names(&compact), ["compact"]);
        assert!(
            filter(&entries, "context")
                .iter()
                .any(|e| e.name == "compact")
        );
        assert_eq!(filter(&entries, "zzz").len(), 0);
    }

    #[test]
    fn detail_joins_hint_and_description() {
        let entry = PromptEntry::built_in(
            "thinking",
            "<level>",
            "Set the level",
            PromptAction::PickThinking,
        );
        assert_eq!(entry.detail(), "<level> — Set the level");
        let bare = PromptEntry::built_in("stop", "", "Abort", PromptAction::Stop);
        assert_eq!(bare.detail(), "Abort");
    }
}
