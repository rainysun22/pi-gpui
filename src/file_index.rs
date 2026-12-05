//! The files a prompt can mention.
//!
//! pi resolves `@path` arguments itself, so this module answers a narrower
//! question: which relative paths exist under the project, so the mention menu
//! can offer them. It only reads directory entries; it never opens a file.

use std::path::{Path, PathBuf};

use futures::channel::oneshot;

/// Enough to cover a project, few enough to keep the menu responsive.
const FILE_LIMIT: usize = 3000;
const DEPTH_LIMIT: u8 = 8;

/// Directories that never hold prompt material and can be large.
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".venv",
    "node_modules",
    "target",
    "dist",
    "build",
    "__pycache__",
    ".next",
    ".turbo",
    ".cache",
];

/// List the files under `root` as paths relative to it, sorted, with `/`
/// separators. Hidden entries and build output directories are skipped, since a
/// menu of thousands of vendored files helps nobody.
pub(crate) fn list(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut budget = FILE_LIMIT;
    walk(root, root, 0, &mut files, &mut budget);
    files.sort();
    files
}

fn walk(root: &Path, dir: &Path, depth: u8, files: &mut Vec<String>, budget: &mut usize) {
    if *budget == 0 || depth > DEPTH_LIMIT {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        if *budget == 0 {
            return;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') && name != "." {
            continue;
        }
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if is_dir {
            if SKIP_DIRS.iter().any(|skip| name.eq_ignore_ascii_case(skip)) {
                continue;
            }
            walk(root, &entry.path(), depth + 1, files, budget);
        } else if let Ok(relative) = entry.path().strip_prefix(root) {
            *budget -= 1;
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Filter `files` for a mention query: paths that contain every whitespace
/// separated fragment of `query`, case-insensitively. Shorter paths first, so
/// `src/main.rs` beats `src/app/something/main.rs`.
pub(crate) fn matching(files: &[String], query: &str, limit: usize) -> Vec<String> {
    let needles: Vec<String> = query
        .split_whitespace()
        .map(|needle| needle.to_lowercase())
        .collect();
    let mut hits: Vec<&String> = files
        .iter()
        .filter(|file| {
            let haystack = file.to_lowercase();
            needles.iter().all(|needle| haystack.contains(needle))
        })
        .collect();
    hits.sort_by_key(|file| (file.len(), file.as_str()));
    hits.into_iter().take(limit).cloned().collect()
}

/// Scan on a worker thread: a project can be large and the menu must not wait
/// for the UI thread to notice.
pub(crate) fn list_async(root: PathBuf) -> oneshot::Receiver<Vec<String>> {
    let (sender, receiver) = oneshot::channel();
    std::thread::spawn(move || {
        let files = list(&root);
        let _ = sender.send(files);
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pi-gpui-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn lists_relative_paths_and_skips_build_output() {
        let dir = temp_dir("listing");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        std::fs::write(dir.join("README.md"), "").unwrap();
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        std::fs::write(dir.join("target/debug/app"), "").unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/config"), "").unwrap();

        let files = list(&dir);
        assert_eq!(
            files,
            vec!["README.md".to_string(), "src/main.rs".to_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_fragments_and_prefers_short_paths() {
        let files = vec![
            "src/app/main.rs".to_string(),
            "src/main.rs".to_string(),
            "docs/main.md".to_string(),
        ];
        assert_eq!(
            matching(&files, "main", 2),
            vec!["src/main.rs", "docs/main.md"]
        );
        assert_eq!(
            matching(&files, "src main", 5),
            vec!["src/main.rs", "src/app/main.rs"]
        );
        assert!(matching(&files, "nothing", 5).is_empty());
    }
}
