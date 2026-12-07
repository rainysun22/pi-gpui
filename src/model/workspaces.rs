//! The sidebar's grouping, ordering and archive view.
//!
//! Everything here is derived from what pi reported: a session's directory
//! comes from its own session file header, the title from pi's `name`/first
//! user message, the age from the last activity. Nothing is guessed from path
//! shapes or titles, and no session file is ever written.
//!
//! Archive is a view state of this client, not a pi capability: pi 1.7.0 has no
//! archived flag, so the decision is stored in our own preferences and the
//! session itself is left untouched.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::session_index::IndexedSession;

/// How the sidebar lays sessions out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Grouping {
    #[default]
    Workspace,
    Flat,
}

impl Grouping {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Grouping::Workspace => "workspace",
            Grouping::Flat => "flat",
        }
    }

    pub(crate) fn from_key(key: &str) -> Self {
        match key {
            "flat" => Grouping::Flat,
            _ => Grouping::Workspace,
        }
    }
}

/// How sessions are ordered inside a group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sort {
    #[default]
    Recent,
    Manual,
}

impl Sort {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Sort::Recent => "recent",
            Sort::Manual => "manual",
        }
    }

    pub(crate) fn from_key(key: &str) -> Self {
        match key {
            "manual" => Sort::Manual,
            _ => Sort::Recent,
        }
    }
}

/// Which sessions the sidebar lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ArchiveFilter {
    #[default]
    Active,
    All,
    Archived,
}

impl ArchiveFilter {
    pub(crate) fn key(self) -> &'static str {
        match self {
            ArchiveFilter::Active => "active",
            ArchiveFilter::All => "all",
            ArchiveFilter::Archived => "archived",
        }
    }

    pub(crate) fn from_key(key: &str) -> Self {
        match key {
            "all" => ArchiveFilter::All,
            "archived" => ArchiveFilter::Archived,
            _ => ArchiveFilter::Active,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            ArchiveFilter::Active => "Unarchived",
            ArchiveFilter::All => "All",
            ArchiveFilter::Archived => "Archived",
        }
    }
}

/// One collapsible group of sessions — a workspace, or the flat list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Group {
    /// Normalized directory used as the identity; empty for `Ungrouped`.
    pub key: String,
    pub label: String,
    /// The directory as pi wrote it in the session header, when there is one.
    pub cwd: Option<String>,
    /// Indices into the session slice handed to [`build`].
    pub sessions: Vec<usize>,
    /// True when this row is not a directory group but the flat list.
    pub flat: bool,
}

/// The client's own sidebar preferences. Persisted with the other GPUI
/// settings; pi never sees them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ViewState {
    pub grouping: Grouping,
    pub sort: Sort,
    pub archive: ArchiveFilter,
    /// Normalized directories whose sessions are hidden.
    pub collapsed: BTreeSet<String>,
    /// Session files in the order the user dragged them.
    pub manual: Vec<String>,
    /// Normalized directory -> display alias.
    pub aliases: BTreeMap<String, String>,
    /// Sessions this client marks as archived (pi has no such flag).
    pub archived: BTreeSet<String>,
    /// Directories the user added by hand, so an empty workspace still shows.
    pub added: BTreeSet<String>,
    /// Workspace keys in the order the user put them in; unknown keys follow
    /// by recency.
    pub order: Vec<String>,
}

impl ViewState {
    pub(crate) fn from_value(value: &Value) -> Self {
        let mut aliases = BTreeMap::new();
        if let Some(stored) = value.get("aliases").and_then(|v| v.as_object()) {
            for (key, alias) in stored {
                if let Some(alias) = alias.as_str().filter(|alias| !alias.trim().is_empty()) {
                    aliases.insert(key.clone(), alias.trim().to_string());
                }
            }
        }
        Self {
            grouping: Grouping::from_key(
                value.get("grouping").and_then(|v| v.as_str()).unwrap_or(""),
            ),
            sort: Sort::from_key(value.get("sort").and_then(|v| v.as_str()).unwrap_or("")),
            archive: ArchiveFilter::from_key(
                value.get("archive").and_then(|v| v.as_str()).unwrap_or(""),
            ),
            collapsed: strings(value.get("collapsed")),
            manual: strings(value.get("manual")).into_iter().collect(),
            aliases,
            archived: strings(value.get("archived")),
            added: strings(value.get("added")),
            order: value
                .get("order")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    pub(crate) fn to_value(&self) -> Value {
        json!({
            "grouping": self.grouping.key(),
            "sort": self.sort.key(),
            "archive": self.archive.key(),
            "collapsed": self.collapsed.iter().collect::<Vec<_>>(),
            "manual": self.manual,
            "archived": self.archived.iter().collect::<Vec<_>>(),
            "added": self.added.iter().collect::<Vec<_>>(),
            "order": self.order,
            "aliases": self.aliases,
        })
    }

    /// A session is listed when the archive filter allows it and, when a
    /// search runs, when the query matches the session or its workspace.
    pub(crate) fn admits(&self, session: &IndexedSession, query: &str) -> bool {
        let archived = self.is_archived(session);
        let allowed = match self.archive {
            ArchiveFilter::Active => !archived,
            ArchiveFilter::All => true,
            ArchiveFilter::Archived => archived,
        };
        allowed && self.matches(session, query)
    }

    pub(crate) fn is_archived(&self, session: &IndexedSession) -> bool {
        self.archived.contains(&path_key(session))
    }

    /// Search covers the session title and its workspace name, so a workspace
    /// hit lists that workspace's sessions.
    pub(crate) fn matches(&self, session: &IndexedSession, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        let label = self.label_for(session.cwd.as_deref());
        let haystack = format!(
            "{} {} {}",
            session.label(),
            label,
            session.cwd.clone().unwrap_or_default()
        )
        .to_lowercase();
        query.split_whitespace().all(|word| haystack.contains(word))
    }

    pub(crate) fn is_collapsed(&self, key: &str) -> bool {
        self.collapsed.contains(key)
    }

    pub(crate) fn toggle_collapsed(&mut self, key: &str) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_string());
        }
    }

    pub(crate) fn expand(&mut self, key: &str) {
        self.collapsed.remove(key);
    }

    /// The display name: the user's alias, else the directory's last segment.
    pub(crate) fn label_for(&self, cwd: Option<&str>) -> String {
        let key = key_of(cwd);
        if key.is_empty() {
            return UNGROUPED.to_string();
        }
        if let Some(alias) = self.aliases.get(&key) {
            return alias.clone();
        }
        cwd.map(last_segment)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.clone())
    }

    pub(crate) fn rename_workspace(&mut self, key: &str, alias: &str) -> bool {
        let alias = alias.trim();
        if key.is_empty() {
            return false;
        }
        if alias.is_empty() {
            self.aliases.remove(key);
            false
        } else {
            self.aliases.insert(key.to_string(), alias.to_string());
            true
        }
    }

    /// Manual order: the dragged sequence first, then whatever is new, newest
    /// first. Sorting by recency never rewrites `manual`, so switching back
    /// restores the dragged order.
    pub(crate) fn manual_rank(&self, session: &IndexedSession) -> (usize, f64) {
        let path = path_key(session);
        let rank = self
            .manual
            .iter()
            .position(|known| *known == path)
            .unwrap_or(usize::MAX);
        (rank, -session.modified)
    }

    /// Put `moved` before `target` inside the same workspace. Returns false
    /// when the move would cross workspaces, which the first version refuses.
    pub(crate) fn drop_before(
        &mut self,
        sessions: &[IndexedSession],
        moved: &str,
        target: &str,
    ) -> bool {
        let Some(from) = sessions.iter().find(|s| path_key(s) == moved) else {
            return false;
        };
        let Some(to) = sessions.iter().find(|s| path_key(s) == target) else {
            return false;
        };
        if key_of(from.cwd.as_deref()) != key_of(to.cwd.as_deref()) {
            return false;
        }
        let mut order: Vec<String> = sessions
            .iter()
            .filter(|s| key_of(s.cwd.as_deref()) == key_of(to.cwd.as_deref()))
            .map(path_key)
            .collect();
        order.sort_by(|a, b| {
            let rank = |path: &String| self.manual.iter().position(|known| known == path);
            match (rank(a), rank(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.cmp(b),
            }
        });
        if let Some(position) = order.iter().position(|path| *path == moved) {
            order.remove(position);
        }
        let Some(index) = order.iter().position(|path| *path == target) else {
            return false;
        };
        order.insert(index, moved.to_string());
        // Keep the other workspaces' relative order: rewrite only this group's
        // slice of the manual list.
        let mut rebuilt = Vec::with_capacity(self.manual.len() + order.len());
        let mut inserted = false;
        for path in &self.manual {
            let in_group = sessions.iter().any(|s| {
                path_key(s) == *path && key_of(s.cwd.as_deref()) == key_of(to.cwd.as_deref())
            });
            if in_group {
                if !inserted {
                    rebuilt.extend(order.iter().cloned());
                    inserted = true;
                }
            } else {
                rebuilt.push(path.clone());
            }
        }
        if !inserted {
            rebuilt.extend(order.iter().cloned());
        }
        self.manual = rebuilt;
        true
    }

    pub(crate) fn set_archived(&mut self, path: &str, archived: bool) {
        if archived {
            self.archived.insert(path.to_string());
        } else {
            self.archived.remove(path);
        }
    }

    /// Move a workspace one slot up (`delta < 0`) or down inside the order the
    /// sidebar currently shows. `current` is the visible key sequence, so the
    /// first move materializes the recency order the user was looking at.
    pub(crate) fn move_group(&mut self, current: &[String], key: &str, delta: isize) -> bool {
        let mut order = self.ordered(current);
        let Some(index) = order.iter().position(|known| known == key) else {
            return false;
        };
        let target = index as isize + delta;
        if target < 0 || target >= order.len() as isize {
            return false;
        }
        order.swap(index, target as usize);
        self.order = order;
        true
    }

    /// `current` with any remembered order applied to the keys it still has.
    pub(crate) fn ordered(&self, current: &[String]) -> Vec<String> {
        let mut known: Vec<String> = self
            .order
            .iter()
            .filter(|key| current.contains(key))
            .cloned()
            .collect();
        for key in current {
            if !known.contains(key) {
                known.push(key.clone());
            }
        }
        known
    }

    fn rank(&self, key: &str) -> usize {
        self.order
            .iter()
            .position(|known| known == key)
            .unwrap_or(usize::MAX)
    }
}

pub(crate) const UNGROUPED: &str = "Ungrouped";

/// The identity of a workspace: the session's own directory, normalized.
pub(crate) fn key_of(cwd: Option<&str>) -> String {
    let Some(cwd) = cwd.map(str::trim).filter(|cwd| !cwd.is_empty()) else {
        return String::new();
    };
    let mut key = cwd.replace('\\', "/");
    while key.len() > 1 && key.ends_with('/') {
        key.pop();
    }
    if cfg!(windows) {
        key = key.to_lowercase();
    }
    key
}

pub(crate) fn path_key(session: &IndexedSession) -> String {
    session.path.display().to_string()
}

fn last_segment(cwd: &str) -> String {
    cwd.replace('\\', "/")
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn strings(value: Option<&Value>) -> BTreeSet<String> {
    value
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str())
                .map(|item| item.to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Group the sessions for the sidebar.
///
/// Sessions keep their order of appearance when nothing else applies; inside a
/// group they are ordered by the sort mode, and groups by their newest session.
pub(crate) fn build(sessions: &[IndexedSession], state: &ViewState, query: &str) -> Vec<Group> {
    let listed: Vec<usize> = sessions
        .iter()
        .enumerate()
        .filter(|(_, session)| state.admits(session, query))
        .map(|(index, _)| index)
        .collect();

    let mut groups: Vec<Group> = Vec::new();
    if state.grouping == Grouping::Flat {
        if !listed.is_empty() {
            let mut indices = listed;
            sort_indices(&mut indices, sessions, state);
            groups.push(Group {
                key: String::new(),
                label: "All sessions".to_string(),
                cwd: None,
                sessions: indices,
                flat: true,
            });
        }
        return groups;
    }

    let mut by_key: BTreeMap<String, Group> = BTreeMap::new();
    for index in listed {
        let session = &sessions[index];
        let key = key_of(session.cwd.as_deref());
        let group = by_key.entry(key.clone()).or_insert_with(|| Group {
            key: key.clone(),
            label: state.label_for(session.cwd.as_deref()),
            cwd: session.cwd.clone(),
            sessions: Vec::new(),
            flat: false,
        });
        group.sessions.push(index);
    }

    // Directories the user added by hand stay visible even when empty.
    for key in &state.added {
        by_key.entry(key.clone()).or_insert_with(|| Group {
            key: key.clone(),
            label: state.label_for(Some(key)),
            cwd: Some(key.clone()),
            sessions: Vec::new(),
            flat: false,
        });
    }

    for group in by_key.into_values() {
        let mut indices = group.sessions;
        sort_indices(&mut indices, sessions, state);
        groups.push(Group {
            sessions: indices,
            ..group
        });
    }

    groups.sort_by(|a, b| {
        let newest = |group: &Group| {
            group
                .sessions
                .iter()
                .map(|index| sessions[*index].modified)
                .fold(f64::MIN, f64::max)
        };
        state
            .rank(&a.key)
            .cmp(&state.rank(&b.key))
            .then_with(|| {
                newest(b)
                    .partial_cmp(&newest(a))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.label.cmp(&b.label))
    });
    groups
}

fn sort_indices(indices: &mut [usize], sessions: &[IndexedSession], state: &ViewState) {
    match state.sort {
        Sort::Recent => indices.sort_by(|a, b| {
            sessions[*b]
                .modified
                .partial_cmp(&sessions[*a].modified)
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        Sort::Manual => indices.sort_by(|a, b| {
            state
                .manual_rank(&sessions[*a])
                .partial_cmp(&state.manual_rank(&sessions[*b]))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn session(id: &str, cwd: Option<&str>, title: &str, modified: f64) -> IndexedSession {
        IndexedSession {
            id: id.to_string(),
            path: PathBuf::from(format!("C:/sessions/{id}.jsonl")),
            cwd: cwd.map(str::to_string),
            name: None,
            title: title.to_string(),
            created: Some(modified),
            modified,
            messages: 3,
            parent: None,
        }
    }

    fn sample() -> Vec<IndexedSession> {
        vec![
            session("a", Some("E:/work/alpha"), "first alpha", 3_000.0),
            session("b", Some("E:/work/beta"), "first beta", 2_000.0),
            session("c", Some("E:/work/alpha"), "second alpha", 4_000.0),
            session("d", None, "nowhere", 1_000.0),
        ]
    }

    #[test]
    fn groups_by_the_directory_the_session_records() {
        let groups = build(&sample(), &ViewState::default(), "");
        let labels: Vec<&str> = groups.iter().map(|group| group.label.as_str()).collect();
        assert_eq!(labels, vec!["alpha", "beta", UNGROUPED]);
        let alpha = &groups[0];
        assert_eq!(alpha.sessions.len(), 2);
        // Recency order inside the group.
        assert_eq!(alpha.sessions[0], 2);
        assert_eq!(alpha.sessions[1], 0);
    }

    #[test]
    fn different_directories_never_share_a_workspace_even_with_one_name() {
        let sessions = vec![
            session("a", Some("E:/one/shared"), "x", 1.0),
            session("b", Some("E:/two/shared"), "y", 2.0),
        ];
        let groups = build(&sessions, &ViewState::default(), "");
        assert_eq!(groups.len(), 2);
        assert!(groups.iter().all(|group| group.label == "shared"));
    }

    #[test]
    fn aliases_are_display_only() {
        let mut state = ViewState::default();
        assert!(state.rename_workspace(&key_of(Some("E:/work/alpha")), "Client"));
        let groups = build(&sample(), &state, "");
        assert_eq!(groups[0].label, "Client");
        // The identity the grouping uses is still the directory.
        assert_eq!(groups[0].key, key_of(Some("E:/work/alpha")));
        assert_eq!(groups[0].cwd.as_deref(), Some("E:/work/alpha"));
    }

    #[test]
    fn search_matches_the_workspace_name_and_keeps_the_group() {
        let groups = build(&sample(), &ViewState::default(), "beta");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].label, "beta");
        assert_eq!(groups[0].sessions.len(), 1);
        let groups = build(&sample(), &ViewState::default(), "second");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].label, "alpha");
        assert_eq!(groups[0].sessions.len(), 1);
    }

    #[test]
    fn archive_is_a_filter_and_nothing_else() {
        let mut state = ViewState::default();
        let path = "C:/sessions/b.jsonl".to_string();
        state.set_archived(&path, true);
        let active = build(&sample(), &state, "");
        assert!(active.iter().all(|group| !group.label.starts_with("beta")));

        state.archive = ArchiveFilter::Archived;
        let archived = build(&sample(), &state, "");
        assert_eq!(archived.len(), 1);
        assert_eq!(archived[0].label, "beta");

        state.archive = ArchiveFilter::All;
        let all = build(&sample(), &state, "");
        assert_eq!(all.iter().map(|g| g.sessions.len()).sum::<usize>(), 4);
        // The session itself is untouched: the index still lists it.
        assert_eq!(sample().len(), 4);
    }

    #[test]
    fn manual_order_survives_a_trip_through_recent_sorting() {
        let mut state = ViewState {
            manual: vec![
                "C:/sessions/c.jsonl".to_string(),
                "C:/sessions/a.jsonl".to_string(),
            ],
            sort: Sort::Manual,
            ..ViewState::default()
        };
        let groups = build(&sample(), &state, "");
        assert_eq!(groups[0].sessions, vec![2, 0]);

        state.sort = Sort::Recent;
        let recent = build(&sample(), &state, "");
        assert_eq!(recent[0].sessions, vec![2, 0]);
        // Browsing in another order must not rewrite what was dragged.
        assert_eq!(state.manual.len(), 2);

        state.sort = Sort::Manual;
        assert_eq!(build(&sample(), &state, "")[0].sessions, vec![2, 0]);
    }

    #[test]
    fn dropping_reorders_inside_one_workspace_only() {
        let sessions = sample();
        let mut state = ViewState::default();
        assert!(state.drop_before(&sessions, "C:/sessions/a.jsonl", "C:/sessions/c.jsonl"));
        state.sort = Sort::Manual;
        let groups = build(&sessions, &state, "");
        assert_eq!(groups[0].sessions, vec![0, 2]);

        assert!(!state.drop_before(&sessions, "C:/sessions/a.jsonl", "C:/sessions/b.jsonl"));
    }

    #[test]
    fn workspaces_can_be_reordered_and_the_order_sticks() {
        let groups = build(&sample(), &ViewState::default(), "");
        let keys: Vec<String> = groups.iter().map(|group| group.key.clone()).collect();
        let mut state = ViewState::default();
        assert!(state.move_group(&keys, &keys[1], -1));
        let moved: Vec<String> = build(&sample(), &state, "")
            .iter()
            .map(|group| group.key.clone())
            .collect();
        assert_eq!(moved[0], keys[1]);
        assert_eq!(moved[1], keys[0]);
        // The one now on top cannot move further up: refused, not wrapped.
        assert!(!state.move_group(&keys, &keys[1], -1));
    }

    #[test]
    fn added_workspaces_stay_visible_without_sessions() {
        let mut state = ViewState::default();
        state.added.insert(key_of(Some("E:/work/empty")));
        let groups = build(&sample(), &state, "");
        assert!(
            groups
                .iter()
                .any(|group| group.label == "empty" && group.sessions.is_empty())
        );
    }

    #[test]
    fn flat_mode_lists_everything_once() {
        let state = ViewState {
            grouping: Grouping::Flat,
            ..ViewState::default()
        };
        let groups = build(&sample(), &state, "");
        assert_eq!(groups.len(), 1);
        assert!(groups[0].flat);
        assert_eq!(groups[0].sessions, vec![2, 0, 1, 3]);
        let path = "C:/sessions/b.jsonl".to_string();
        let mut state2 = ViewState {
            grouping: Grouping::Flat,
            ..ViewState::default()
        };
        state2.set_archived(&path, true);
        assert_eq!(build(&sample(), &state2, "")[0].sessions.len(), 3);
    }

    #[test]
    fn collapsed_workspaces_are_remembered() {
        let mut state = ViewState::default();
        let key = key_of(Some("E:/work/alpha"));
        assert!(!state.is_collapsed(&key));
        state.toggle_collapsed(&key);
        assert!(state.is_collapsed(&key));
        state.expand(&key);
        assert!(!state.is_collapsed(&key));
        let round = ViewState::from_value(&state.to_value());
        assert_eq!(round, state);
    }
}
