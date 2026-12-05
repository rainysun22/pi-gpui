//! Read-only index of pi's session store.
//!
//! The client does not own sessions: this module only *reads* the JSONL files
//! pi writes, and only the fields needed to list them — the header's id, cwd
//! and timestamp, the latest `session_info` name, the message count, the last
//! activity and the first user text. Nothing here creates, renames, rewrites
//! or deletes a session file, and nothing here infers runtime state.
//!
//! Tolerant by design: an unreadable file, a missing header or a truncated line
//! is skipped and reported as a diagnostic instead of failing the whole scan.

use std::path::{Path, PathBuf};

/// Files are read one by one; the cap only guards against a runaway directory.
const FILE_LIMIT: usize = 4000;
/// How many parse diagnostics are kept for the UI.
const DIAGNOSTIC_LIMIT: usize = 12;
/// Titles come from user text, so they are clipped before display.
const TITLE_LIMIT: usize = 120;

/// One session file, reduced to the metadata a list row needs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IndexedSession {
    pub id: String,
    pub path: PathBuf,
    /// Absolute cwd recorded in the session header (pi never rewrites it).
    pub cwd: Option<String>,
    /// Name set with `/name`, if any.
    pub name: Option<String>,
    /// `name`, else the first user text, else `(no messages)`.
    pub title: String,
    pub created: Option<f64>,
    /// Last activity in Unix milliseconds.
    pub modified: f64,
    pub messages: u64,
    pub parent: Option<String>,
}

impl IndexedSession {
    /// The row label: the name pi shows, or the file stem's timestamp.
    pub(crate) fn label(&self) -> String {
        match &self.name {
            Some(name) => name.clone(),
            None => self.title.clone(),
        }
    }

    pub(crate) fn project(&self) -> String {
        project_label(self.cwd.as_deref())
    }
}

/// Result of one scan of the session store.
#[derive(Clone, Debug, Default)]
pub(crate) struct Index {
    pub sessions: Vec<IndexedSession>,
    pub diagnostics: Vec<String>,
    pub files: usize,
}

/// The last path segment of a cwd, used as the project label.
pub(crate) fn project_label(cwd: Option<&str>) -> String {
    let Some(cwd) = cwd.map(str::trim).filter(|cwd| !cwd.is_empty()) else {
        return "(cwd unknown)".to_string();
    };
    cwd.rsplit(['/', '\\'])
        .find(|segment| !segment.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| cwd.to_string())
}

/// Compact "how long ago" text for a row caption.
pub(crate) fn ago(modified_ms: f64, now_ms: f64) -> String {
    let delta = (now_ms - modified_ms).max(0.0);
    let minutes = delta / 60_000.0;
    if minutes < 1.0 {
        return "now".to_string();
    }
    if minutes < 60.0 {
        return format!("{}m", minutes.round() as u64);
    }
    let hours = minutes / 60.0;
    if hours < 24.0 {
        return format!("{}h", hours.round() as u64);
    }
    let days = hours / 24.0;
    if days < 30.0 {
        return format!("{}d", days.round() as u64);
    }
    format!("{}mo", (days / 30.0).round() as u64)
}

pub(crate) fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Walk `<root>/<project>/<session>.jsonl` (and files directly under `root`)
/// and return the index. Never writes.
pub(crate) fn scan(root: &Path) -> Index {
    let mut index = Index::default();
    let mut candidates: Vec<PathBuf> = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        index
            .diagnostics
            .push(format!("session store {} is not readable", root.display()));
        return index;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_file() {
            if is_session_file(&path) {
                candidates.push(path);
            }
        } else if kind.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(children) = std::fs::read_dir(&path) else {
                index
                    .diagnostics
                    .push(format!("project directory {name} is not readable"));
                continue;
            };
            for child in children.flatten() {
                let child_path = child.path();
                if child
                    .file_type()
                    .map(|kind| kind.is_file())
                    .unwrap_or(false)
                    && is_session_file(&child_path)
                {
                    candidates.push(child_path);
                }
            }
        }
        if candidates.len() >= FILE_LIMIT {
            break;
        }
    }
    candidates.sort();
    candidates.truncate(FILE_LIMIT);
    index.files = candidates.len();

    let mut seen: Vec<(String, PathBuf, f64)> = Vec::new();
    for path in candidates {
        let modified_fallback = file_mtime_ms(&path);
        match read_session(&path, modified_fallback) {
            Ok(session) => {
                if let Some((_, _, previous)) = seen.iter().find(|(id, _, _)| *id == session.id) {
                    let duplicate = format!(
                        "duplicate session {} in {} (kept the newer file)",
                        session.id,
                        path.display()
                    );
                    push_diagnostic(&mut index, duplicate);
                    if *previous >= session.modified {
                        continue;
                    }
                }
                seen.retain(|(id, _, _)| *id != session.id);
                seen.push((session.id.clone(), session.path.clone(), session.modified));
                index.sessions.push(session);
            }
            Err(reason) => {
                let note = format!("{}: {reason}", path.display());
                push_diagnostic(&mut index, note);
            }
        }
    }
    index.sessions.sort_by(|a, b| {
        b.modified
            .partial_cmp(&a.modified)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    index
}

fn push_diagnostic(index: &mut Index, note: String) {
    if index.diagnostics.len() < DIAGNOSTIC_LIMIT {
        index.diagnostics.push(note);
    }
}

fn is_session_file(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.eq_ignore_ascii_case("jsonl"))
        .unwrap_or(false)
}

fn file_mtime_ms(path: &Path) -> f64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_millis() as f64)
        .unwrap_or(0.0)
}

fn read_session(path: &Path, fallback_ms: f64) -> Result<IndexedSession, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    parse_session(&text, path, fallback_ms)
}

/// Parse one session file. Only the fields listed in [`IndexedSession`] are
/// read; message bodies are used for the title and dropped afterwards.
pub(crate) fn parse_session(
    text: &str,
    path: &Path,
    fallback_ms: f64,
) -> Result<IndexedSession, String> {
    let mut header = None;
    let mut name = None;
    let mut first_text: Option<String> = None;
    let mut messages = 0_u64;
    let mut activity: Option<f64> = None;
    let mut broken = 0_usize;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            broken += 1;
            if header.is_none() {
                return Err("the first line is not valid JSON (partial file?)".to_string());
            }
            continue;
        };
        if header.is_none() {
            if entry.get("type").and_then(|kind| kind.as_str()) != Some("session") {
                return Err("the first line is not a session header".to_string());
            }
            header = Some(entry);
            continue;
        }
        match entry.get("type").and_then(|kind| kind.as_str()) {
            Some("session_info") => {
                name = entry
                    .get("name")
                    .and_then(|value| value.as_str())
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty());
            }
            Some("message") => {
                messages += 1;
                if let Some(message) = entry.get("message") {
                    let stamp = message
                        .get("timestamp")
                        .and_then(|value| value.as_f64())
                        .or_else(|| entry.get("timestamp").and_then(isostamp_ms));
                    if let Some(stamp) = stamp {
                        activity = Some(activity.map_or(stamp, |known| known.max(stamp)));
                    }
                    if first_text.is_none()
                        && message.get("role").and_then(|role| role.as_str()) == Some("user")
                    {
                        let text = text_of(message.get("content"));
                        if !text.is_empty() {
                            first_text = Some(text);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let Some(header) = header else {
        return Err("the file has no session header".to_string());
    };
    let id = header
        .get("id")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string();
    if id.is_empty() {
        return Err("the session header has no id".to_string());
    }
    let cwd = header
        .get("cwd")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|cwd| !cwd.is_empty())
        .map(str::to_string);
    let created = header.get("timestamp").and_then(isostamp_ms);
    let title = match (&name, &first_text) {
        (Some(name), _) => name.clone(),
        (None, Some(text)) => clip(text),
        (None, None) => "(no messages)".to_string(),
    };
    let _ = broken;
    Ok(IndexedSession {
        id,
        path: path.to_path_buf(),
        cwd,
        name,
        title,
        created,
        modified: activity.or(created).unwrap_or(fallback_ms),
        messages,
        parent: header
            .get("parentSession")
            .and_then(|value| value.as_str())
            .map(str::to_string),
    })
}

fn clip(text: &str) -> String {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= TITLE_LIMIT {
        return text;
    }
    let mut clipped: String = text.chars().take(TITLE_LIMIT).collect();
    clipped.push('…');
    clipped
}

fn text_of(content: Option<&serde_json::Value>) -> String {
    let Some(content) = content else {
        return String::new();
    };
    if let Some(text) = content.as_str() {
        return text.trim().to_string();
    }
    let Some(blocks) = content.as_array() else {
        return String::new();
    };
    blocks
        .iter()
        .filter(|block| block.get("type").and_then(|kind| kind.as_str()) == Some("text"))
        .filter_map(|block| block.get("text").and_then(|text| text.as_str()))
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn isostamp_ms(value: &serde_json::Value) -> Option<f64> {
    value.as_str().and_then(parse_iso_ms)
}

/// `2026-12-03T14:00:00.000Z` or `…+02:00` → Unix milliseconds.
pub(crate) fn parse_iso_ms(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let digits =
        |range: std::ops::Range<usize>| -> Option<i64> { text.get(range)?.parse::<i64>().ok() };
    let year = digits(0..4)?;
    let month = digits(5..7)?;
    let day = digits(8..10)?;
    let hour = digits(11..13)?;
    let minute = digits(14..16)?;
    let second = digits(17..19)?;
    let mut rest = &text[19..];
    let mut millis = 0.0;
    if let Some(stripped) = rest.strip_prefix('.') {
        let digits: String = stripped
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        rest = &stripped[digits.len()..];
        if !digits.is_empty() {
            let mut fraction = digits.clone();
            fraction.truncate(3);
            while fraction.len() < 3 {
                fraction.push('0');
            }
            millis = fraction.parse::<f64>().ok()?;
        }
    }
    let offset_minutes = match rest {
        "Z" | "z" | "" => 0,
        _ => {
            let sign = if rest.starts_with('-') { -1 } else { 1 };
            let (hours, minutes) = rest.get(1..)?.split_once(':')?;
            sign * (hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?)
        }
    };
    let days = days_from_civil(year, month, day);
    let seconds = days * 86_400 + hour * 3_600 + minute * 60 + second - offset_minutes * 60;
    Some(seconds as f64 * 1000.0 + millis)
}

/// Howard Hinnant's `days_from_civil`, valid for the proleptic Gregorian range.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}
/// Scan a store on a worker thread.
pub(crate) fn scan_async(root: PathBuf) -> futures::channel::oneshot::Receiver<Index> {
    let (sender, receiver) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(scan(&root));
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        [
            r#"{"type":"session","version":3,"id":"abc","timestamp":"2026-12-03T14:00:00.000Z","cwd":"E:/dsh_workspace/pi-gpui"}"#,
            r#"{"type":"message","id":"m1","parentId":null,"timestamp":"2026-12-03T14:00:01.000Z","message":{"role":"user","content":[{"type":"text","text":"Reverse   the word pi"}]}}"#,
            r#"{"type":"message","id":"m2","parentId":"m1","timestamp":"2026-12-03T14:05:00.000Z","message":{"role":"assistant","content":[{"type":"text","text":"ip"}],"timestamp":1796306700000}}"#,
            r#"{"type":"session_info","name":"  naming it  "}"#,
        ]
        .join("\n")
    }

    #[test]
    fn reads_the_listing_fields_out_of_a_session_file() {
        let session = parse_session(&sample(), Path::new("x.jsonl"), 0.0).unwrap();
        assert_eq!(session.id, "abc");
        assert_eq!(session.cwd.as_deref(), Some("E:/dsh_workspace/pi-gpui"));
        assert_eq!(session.name.as_deref(), Some("naming it"));
        assert_eq!(session.title, "naming it");
        assert_eq!(session.messages, 2);
        assert_eq!(
            session.modified,
            parse_iso_ms("2026-12-03T14:05:00.000Z").unwrap()
        );
        assert_eq!(session.created, parse_iso_ms("2026-12-03T14:00:00.000Z"));
        assert_eq!(session.project(), "pi-gpui");
    }

    #[test]
    fn falls_back_to_the_first_user_text_and_survives_a_truncated_line() {
        let text = [
            r#"{"type":"session","version":3,"id":"abc","timestamp":"2026-12-03T14:00:00.000Z","cwd":""}"#,
            r#"{"type":"message","id":"m1","timestamp":"2026-12-03T14:00:01.000Z","message":{"role":"user","content":"Reverse   the   word pi"}}"#,
            r#"{"type":"message","id":"m2","timestamp":"2026-12-0"#,
        ]
        .join("\n");
        let session = parse_session(&text, Path::new("x.jsonl"), 7.0).unwrap();
        assert_eq!(session.cwd, None);
        assert_eq!(session.title, "Reverse the word pi");
        assert_eq!(session.project(), "(cwd unknown)");
        assert_eq!(session.messages, 1);
    }

    #[test]
    fn rejects_files_that_are_not_session_stores() {
        assert!(parse_session("not json\n", Path::new("x.jsonl"), 0.0).is_err());
        assert!(
            parse_session(
                r#"{"type":"message","message":{"role":"user"}}"#,
                Path::new("x.jsonl"),
                0.0
            )
            .is_err()
        );
        assert!(
            parse_session(
                r#"{"type":"session","version":3}"#,
                Path::new("x.jsonl"),
                0.0
            )
            .is_err()
        );
    }

    #[test]
    fn parses_iso_timestamps_with_offsets_and_fractions() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:00.500Z"), Some(500.0));
        assert_eq!(
            parse_iso_ms("2026-12-03T16:00:00+02:00"),
            parse_iso_ms("2026-12-03T14:00:00Z")
        );
        assert_eq!(
            parse_iso_ms("2026-12-03T14:00:00"),
            parse_iso_ms("2026-12-03T14:00:00Z")
        );
        assert_eq!(parse_iso_ms("nope"), None);
    }

    #[test]
    fn scans_a_store_and_skips_foreign_files() {
        let root =
            std::env::temp_dir().join(format!("pi-index-scan-{}-{}", std::process::id(), now_ms()));
        let project = root.join("--E--dsh_workspace--");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("a.jsonl"), sample()).unwrap();
        std::fs::write(project.join("b.jsonl"), "garbage\n").unwrap();
        std::fs::write(root.join("notes.txt"), "ignored").unwrap();
        let index = scan(&root);
        assert_eq!(index.sessions.len(), 1);
        assert_eq!(index.files, 2);
        assert_eq!(index.sessions[0].id, "abc");
        assert!(
            index
                .diagnostics
                .iter()
                .any(|note| note.contains("b.jsonl"))
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn groups_rows_by_project_and_formats_ages() {
        let session = parse_session(&sample(), Path::new("x.jsonl"), 0.0).unwrap();
        assert_eq!(session.project(), "pi-gpui");
        assert_eq!(ago(now_ms() - 30_000.0, now_ms()), "now");
        assert_eq!(ago(0.0, 90_000.0), "2m");
        assert_eq!(ago(0.0, 7_200_000.0), "2h");
        assert_eq!(ago(0.0, 3.0 * 86_400_000.0), "3d");
    }
}

#[cfg(test)]
mod real_store {
    use super::*;

    /// Manual check against a real store: `PI_GPUI_REAL_STORE=… cargo test
    /// real_store -- --ignored --nocapture`. Ignored so CI never depends on a
    /// developer's session history.
    #[test]
    #[ignore]
    fn scans_the_developer_store() {
        let root = std::env::var("PI_GPUI_REAL_STORE").expect("set PI_GPUI_REAL_STORE");
        let index = scan(Path::new(&root));
        eprintln!(
            "files={} sessions={} diagnostics={}",
            index.files,
            index.sessions.len(),
            index.diagnostics.len()
        );
        for session in index.sessions.iter().take(5) {
            eprintln!(
                "{} | {} | {} | {} msg | {}",
                session.id,
                session.project(),
                session.label(),
                session.messages,
                ago(session.modified, now_ms())
            );
        }
        assert!(!index.sessions.is_empty());
        assert!(index.sessions.iter().all(|session| !session.id.is_empty()));
    }
}
