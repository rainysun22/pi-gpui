//! Platform glue: clipboard access, image loading, and handing exported
//! files to the desktop.
//!
//! Kept apart from the pure view helpers so the OS-specific code is easy to
//! audit: Windows shells out to PowerShell for the clipboard, other targets
//! report "no image" and rely on the path-based attach dialog.

use super::*;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
pub(super) fn read_clipboard_png() -> Option<Vec<u8>> {
    let path = std::env::temp_dir().join("pi-gpui-clipboard.png");
    let _ = std::fs::remove_file(&path);
    let target = path.display().to_string().replace(char::from(92), "/");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms;         Add-Type -AssemblyName System.Drawing;         $img=[System.Windows.Forms.Clipboard]::GetImage();         if ($img -ne $null) {{ $img.Save('{target}', [System.Drawing.Imaging.ImageFormat]::Png); $img.Dispose(); 'ok' }}"
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script])
        .output()
        .ok()?;
    if !String::from_utf8_lossy(&output.stdout).contains("ok") {
        return None;
    }
    std::fs::read(&path).ok()
}

#[cfg(not(target_os = "windows"))]
pub(super) fn read_clipboard_png() -> Option<Vec<u8>> {
    None
}

pub(super) fn load_image(path: &str) -> Result<(String, String), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Image path is required".into());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("Cannot read image: {error}"))?;
    let mime = match PathBuf::from(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => return Err("Unsupported image type (png, jpg, gif, webp)".into()),
    };
    Ok((mime.to_string(), rpc::base64(&bytes)))
}

/// Hand a file to the desktop's default handler (browser for `.html`).
pub(super) fn open_path(path: &str) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("No file to open".into());
    }
    if !std::path::Path::new(path).exists() {
        return Err(format!("`{path}` no longer exists"));
    }
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .raw_arg(format!("\"{path}\""))
        .spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(path).spawn();
    result
        .map(|_| ())
        .map_err(|error| format!("Cannot open `{path}`: {error}"))
}

/// Show the file in the platform file manager (Explorer selects it).
pub(super) fn reveal_path(path: &str) -> Result<(), String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("No file to show".into());
    }
    if !std::path::Path::new(path).exists() {
        return Err(format!("`{path}` no longer exists"));
    }
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .args(["-R", path])
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open")
        .arg(
            std::path::Path::new(path)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| std::path::PathBuf::from(path)),
        )
        .spawn();
    result
        .map(|_| ())
        .map_err(|error| format!("Cannot show `{path}`: {error}"))
}
