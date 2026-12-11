//! A part of the screen the person picks, as a PNG for a message
//! (`ovra_capture`): the camera button beside "+" in message boxes. The
//! system's own tool draws the selection; a cancelled one gives nothing.
//! macOS: `screencapture`; Linux: `grim` with `slurp`, else
//! `gnome-screenshot`, when on PATH. The page is told before it starts
//! whether there is a tool (`window.__OVRA_CAPTURE__`).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::caller::main_only;

/// The system's tool for picking a part of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// macOS.
    Screencapture,
    /// wlroots compositors: `slurp` picks, `grim` takes.
    Grim,
    GnomeScreenshot,
}

/// The tool here, from which programs `found` says are on PATH.
fn tool(found: impl Fn(&str) -> bool) -> Option<Tool> {
    if cfg!(target_os = "macos") {
        return Some(Tool::Screencapture);
    }
    if !cfg!(target_os = "linux") {
        return None;
    }
    if found("grim") && found("slurp") {
        Some(Tool::Grim)
    } else if found("gnome-screenshot") {
        Some(Tool::GnomeScreenshot)
    } else {
        None
    }
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}

/// Tells the page, before it starts, that it may offer the camera button.
pub(crate) fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let script = if tool(on_path).is_some() {
        "window.__OVRA_CAPTURE__ = true;"
    } else {
        ""
    };
    tauri::plugin::Builder::new("ovra-capture")
        .js_init_script(script)
        .build()
}

/// The command that takes the picked part into `file`; for `grim`, the
/// selection `slurp` printed.
fn command(tool: Tool, file: &Path, area: Option<&str>) -> Command {
    let mut command = match tool {
        Tool::Screencapture => {
            let mut c = Command::new("screencapture");
            c.args(["-i", "-x"]);
            c
        }
        Tool::Grim => {
            let mut c = Command::new("grim");
            c.args(["-g", area.unwrap_or_default()]);
            c
        }
        Tool::GnomeScreenshot => {
            let mut c = Command::new("gnome-screenshot");
            c.args(["-a", "-f"]);
            c
        }
    };
    command.arg(file);
    command
}

/// A fresh folder for one capture that only this user may enter (0700 on
/// Unix). It must not exist yet, so no other user can have placed it or a
/// file in it beforehand.
fn private_dir() -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = std::env::temp_dir().join(format!(
        "ovra-capture-{}-{}-{nanos}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&dir)?;
    #[cfg(not(unix))]
    std::fs::DirBuilder::new().create(&dir)?;
    Ok(dir)
}

/// macOS's Screen Recording list, where the person lets Ovra capture.
const SCREEN_RECORDING: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

/// Whether the tool's error output says the system refused it the screen
/// (macOS Screen Recording not allowed), as opposed to a cancelled pick,
/// which prints nothing.
fn refused(stderr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stderr).to_lowercase();
    text.contains("could not create image") || text.contains("declined tcc")
}

/// Lets the person pick a part of the screen; its PNG, or empty when they
/// cancelled.
fn take(tool: Tool) -> Result<Vec<u8>, String> {
    let fail = |err: std::io::Error| format!("The screenshot failed: {err}");
    let dir = private_dir().map_err(fail)?;
    let file: PathBuf = dir.join("shot.png");
    let area = if tool == Tool::Grim {
        let picked = Command::new("slurp").output().map_err(fail)?;
        if !picked.status.success() {
            return Ok(Vec::new());
        }
        Some(String::from_utf8_lossy(&picked.stdout).trim().to_owned())
    } else {
        None
    };
    // A cancelled pick leaves no file, whatever the tool's exit code.
    let ran = command(tool, &file, area.as_deref())
        .output()
        .map_err(fail)?;
    let bytes = std::fs::read(&file).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    if bytes.is_empty() && tool == Tool::Screencapture && refused(&ran.stderr) {
        // The press was for a screenshot: the list that allows one opens.
        let _ = Command::new("open").arg(SCREEN_RECORDING).status();
        return Err(
            "Ovra may not record the screen yet. Turn Ovra on in the Screen Recording list, then reopen Ovra."
                .into(),
        );
    }
    Ok(bytes)
}

/// The part of the screen the person picks, as PNG bytes; none when they
/// cancel. For the main window only.
#[tauri::command]
pub(crate) async fn ovra_capture(webview: tauri::Webview) -> Result<tauri::ipc::Response, String> {
    main_only(&webview)?;
    let tool = tool(on_path).ok_or("This computer has no screenshot tool Ovra can use.")?;
    let bytes = tauri::async_runtime::spawn_blocking(move || take(tool))
        .await
        .map_err(|err| format!("The screenshot failed: {err}"))??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_capture_gets_its_own_private_folder() {
        let a = private_dir().unwrap_or_else(|e| panic!("{e}"));
        let b = private_dir().unwrap_or_else(|e| panic!("{e}"));
        assert_ne!(a, b);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&a).map(|m| m.permissions().mode() & 0o777);
            assert_eq!(mode.ok(), Some(0o700));
        }
        let _ = std::fs::remove_dir_all(a);
        let _ = std::fs::remove_dir_all(b);
    }

    #[test]
    fn a_refused_screen_is_told_from_a_cancelled_pick() {
        assert!(refused(
            b"screencapture: Error capturing screenshot: The user declined TCCs for application, window, display capture\n"
        ));
        assert!(refused(b"could not create image from rect\n"));
        assert!(!refused(b""));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_takes_grim_with_slurp_first_else_gnome_screenshot() {
        assert_eq!(tool(|_| true), Some(Tool::Grim));
        assert_eq!(tool(|name| name == "grim"), None);
        assert_eq!(
            tool(|name| name == "gnome-screenshot"),
            Some(Tool::GnomeScreenshot)
        );
        assert_eq!(tool(|_| false), None);
    }

    #[test]
    fn each_tool_writes_the_picked_part_to_the_file() {
        let line = |tool, area| {
            let c = command(tool, Path::new("/tmp/shot.png"), area);
            let args: Vec<String> = c
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            format!("{} {}", c.get_program().to_string_lossy(), args.join(" "))
        };
        assert_eq!(
            line(Tool::Screencapture, None),
            "screencapture -i -x /tmp/shot.png"
        );
        assert_eq!(
            line(Tool::Grim, Some("10,20 30x40")),
            "grim -g 10,20 30x40 /tmp/shot.png"
        );
        assert_eq!(
            line(Tool::GnomeScreenshot, None),
            "gnome-screenshot -a -f /tmp/shot.png"
        );
    }
}
