//! Where the pi-gpui bridge extension lives, and how pi is told to load it.
//!
//! pi's RPC protocol does not expose the session store, the effective settings,
//! project trust, the current cwd, the CLI version or MCP state. pi's own docs
//! answer that with an extension (docs/extensions.md §"Session discovery"): an
//! extension runs inside the pi process, calls the Extensions API and reports
//! back through the extension-UI subprotocol. `extensions/pi-gpui-bridge.ts` is
//! that extension; it is compiled into this binary and written to our own data
//! directory, so passing `-e <path>` never touches the user's pi configuration.
//!
//! `install_global` copies the same file into `~/.pi/agent/extensions/`, which
//! pi discovers on every start. That is opt-in: it makes the two read-only
//! commands visible to the user's terminal pi as well, and it means our code
//! runs in every pi process the user starts.

use std::io;
use std::path::{Path, PathBuf};

/// The file name in both locations.
pub const FILE_NAME: &str = "pi-gpui-bridge.ts";
/// Prefix of the first line of every copy we write; a file without it is not
/// ours and is never overwritten or removed.
const STAMP: &str = "// pi-gpui-bridge v";
/// The bridge source, read at compile time so the shipped binary is
/// self-contained.
const SOURCE: &str = include_str!("../extensions/pi-gpui-bridge.ts");

/// Version stamped into the file, so a stale copy from an older build is
/// replaced instead of being passed to pi forever.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn body() -> String {
    format!("{STAMP}{}\n{SOURCE}", version())
}

/// True when `path` holds a copy this app wrote.
pub fn is_ours(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|text| text.starts_with(STAMP))
        .unwrap_or(false)
}

/// The app's own data directory: `%APPDATA%\pi-gpui` on Windows,
/// `$XDG_DATA_HOME/pi-gpui` (or `~/.local/share/pi-gpui`) elsewhere.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .filter(|value| !value.is_empty())
            .map(|value| PathBuf::from(value).join("pi-gpui"))
    }
    #[cfg(not(windows))]
    {
        if let Some(value) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(value).join("pi-gpui"));
        }
        crate::rpc::home_dir().map(|home| home.join(".local/share/pi-gpui"))
    }
}

/// Where `-e` points: our private copy.
pub fn local_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join(FILE_NAME))
}

/// pi's per-user agent directory (`PI_AGENT_DIR`, else `~/.pi/agent`).
pub fn agent_dir() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("PI_AGENT_DIR").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(value));
    }
    crate::rpc::home_dir().map(|home| home.join(".pi").join("agent"))
}

/// The global extension path pi discovers by itself.
pub fn global_path() -> Option<PathBuf> {
    agent_dir().map(|dir| dir.join("extensions").join(FILE_NAME))
}

fn write_copy(path: &Path) -> io::Result<bool> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let wanted = body();
    if std::fs::read_to_string(path).ok().as_deref() == Some(wanted.as_str()) {
        return Ok(false);
    }
    std::fs::write(path, wanted)?;
    Ok(true)
}

/// Write (or refresh) our private copy and return its path.
pub fn ensure_local() -> io::Result<PathBuf> {
    let path =
        local_path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no data directory"))?;
    write_copy(&path)?;
    Ok(path)
}

/// True when pi will discover the bridge on its own.
pub fn is_global_installed() -> bool {
    global_path().map(|path| is_ours(&path)).unwrap_or(false)
}

/// Install the bridge into pi's global extensions directory.
pub fn install_global() -> io::Result<PathBuf> {
    let path = global_path()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
    write_copy(&path)?;
    Ok(path)
}

/// Remove the bridge from pi's extensions directory. Returns `false` when the
/// file is absent; a file that is not ours is left alone and reported as an
/// error, so a user's own extension can never be deleted by this app.
pub fn remove_global() -> io::Result<bool> {
    let Some(path) = global_path() else {
        return Ok(false);
    };
    remove_at(&path)
}

/// Remove one stamped copy. Absent counts as already removed; anything that is
/// not ours is refused so a user's own extension is never deleted.
fn remove_at(path: &Path) -> io::Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    if !is_ours(path) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} exists but was not written by pi-gpui; remove it by hand",
                path.display()
            ),
        ));
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

/// The arguments that make pi load the bridge: `-e <our copy>`, unless pi
/// already discovers it in the global extensions directory (then passing `-e`
/// again would register both copies).
pub fn launch_args() -> Vec<String> {
    if is_global_installed() {
        return Vec::new();
    }
    match ensure_local() {
        Ok(path) => vec!["-e".to_string(), path.display().to_string()],
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_source_is_stamped_and_non_empty() {
        let text = body();
        assert!(text.starts_with(STAMP));
        assert!(text.contains("pi-gpui:sessions"));
        assert!(text.contains("pi-gpui:env"));
    }

    #[test]
    fn only_stamped_files_count_as_ours() {
        let dir = std::env::temp_dir().join(format!("pi-gpui-bridge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ours = dir.join("ours.ts");
        let theirs = dir.join("theirs.ts");
        std::fs::write(&ours, body()).unwrap();
        std::fs::write(&theirs, "export default 1;\n").unwrap();
        assert!(is_ours(&ours));
        assert!(!is_ours(&theirs));
        assert!(!is_ours(&dir.join("absent.ts")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copies_are_written_once_and_only_ours_are_removed() {
        let dir = std::env::temp_dir().join(format!("pi-gpui-bridge-life-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(FILE_NAME);
        assert!(write_copy(&file).expect("write"), "a fresh copy is written");
        assert!(is_ours(&file));
        assert!(
            !write_copy(&file).expect("rewrite"),
            "an up-to-date copy is left alone"
        );
        assert!(remove_at(&file).expect("remove"));
        assert!(!file.exists());
        assert!(!remove_at(&file).expect("absent"), "already removed");

        std::fs::write(
            &file,
            "// someone else's extension
",
        )
        .unwrap();
        assert!(remove_at(&file).is_err(), "a foreign file is refused");
        assert!(file.exists(), "a foreign file must never be deleted");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
