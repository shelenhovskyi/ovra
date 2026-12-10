//! Project files handed to other apps as the files themselves, the way
//! Finder hands them over: dragged out of the main window
//! (`ovra_drag_out`), and Copy putting them on the clipboard
//! (`ovra_copy_files`). The page names files by project and project path
//! only, so it can hand over nothing outside a project. macOS only for
//! now: elsewhere the page is not told it can (`plugin`), and the commands
//! refuse.

#[cfg(target_os = "macos")]
mod mac;

use std::path::{Path, PathBuf};

use ovra_core::path::RelPath;
use ovra_core::protocol::projects::ProjectId;
use tauri::Manager;

use crate::caller::main_only;

/// Tells the page, before it starts, that it may hand files over
/// (`window.__OVRA_FILES_OUT__`).
pub(crate) fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let script = if cfg!(target_os = "macos") {
        "window.__OVRA_FILES_OUT__ = true;"
    } else {
        ""
    };
    tauri::plugin::Builder::new("ovra-files-out")
        .js_init_script(script)
        .build()
}

/// How far the pointer moves with the button down before it is a drag, in
/// points (AppKit's own drag threshold is about this).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SLOP: f64 = 4.0;

/// A left mouse button event, as the drag watcher sees it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mouse {
    Down,
    Dragged,
    Up,
}

/// The button and the pointer, followed event by event: when a drag the
/// page armed starts.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Default)]
struct Gesture {
    /// Where the button went down and in which window.
    down: Option<((f64, f64), isize)>,
    armed: bool,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Gesture {
    /// Follows one event at `at` in window `window`; true when an armed
    /// drag starts now (once the pointer moved `SLOP` in the same window).
    fn follow(&mut self, kind: Mouse, at: (f64, f64), window: isize) -> bool {
        match kind {
            Mouse::Down => {
                self.down = Some((at, window));
                self.armed = false;
                false
            }
            Mouse::Up => {
                self.down = None;
                self.armed = false;
                false
            }
            Mouse::Dragged => {
                let Some((from, in_window)) = self.down else {
                    return false;
                };
                let go = self.armed
                    && in_window == window
                    && (at.0 - from.0).hypot(at.1 - from.1) >= SLOP;
                if go {
                    self.armed = false;
                }
                go
            }
        }
    }

    /// Arms a drag for the button down now; false when it is not down.
    fn arm(&mut self) -> bool {
        self.armed = self.down.is_some();
        self.armed
    }
}

/// The files at `paths` in the project folder `root`: project paths that
/// name something on disk inside the project, never the folder itself. A
/// link that leads out of the project (or nowhere) is refused: other apps
/// read through it.
fn project_files(root: &Path, paths: &[String]) -> Result<Vec<PathBuf>, String> {
    if paths.is_empty() {
        return Err("No files to hand over.".to_owned());
    }
    let real_root =
        std::fs::canonicalize(root).map_err(|_| "The project folder is gone.".to_owned())?;
    paths
        .iter()
        .map(|raw| {
            let rel = RelPath::parse(raw).map_err(|e| e.message)?;
            if rel.is_root() {
                return Err("Not the project folder itself.".to_owned());
            }
            let path = rel.under(root);
            let real = std::fs::canonicalize(&path)
                .map_err(|_| format!("{} is not there any more.", rel.as_str()))?;
            if !real.starts_with(&real_root) {
                return Err(format!("{} leads out of the project.", rel.as_str()));
            }
            Ok(path)
        })
        .collect()
}

/// The files at `paths` of `project`, for the main window only.
fn files_of(
    webview: &tauri::Webview,
    project: &ProjectId,
    paths: &[String],
) -> Result<Vec<PathBuf>, String> {
    main_only(webview)?;
    let link = webview
        .try_state::<crate::core_link::CoreLink>()
        .ok_or("Ovra is still starting.")?;
    let root: String = link.ask_now(crate::core_calls::Call::ProjectRoot {
        project: project.clone(),
    })?;
    project_files(Path::new(&root), paths)
}

/// Watches for drags out of the window (macOS), logging to the app's cache
/// folder. Call once from the app's setup, on the main thread.
pub(crate) fn setup(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let log = app
            .path()
            .app_cache_dir()
            .ok()
            .filter(|cache| std::fs::create_dir_all(cache).is_ok());
        mac::install(log.map(|cache| cache.join("files-out.log")));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// Arms a drag of the files at `paths` of `project`, as files other apps
/// take, for the mouse button held down now: it starts when the pointer
/// moves. The window hears `dragOutStart` when it starts, `dragOutEnd`
/// when it is over and `dragOutFailed` (with the reason) if it could not
/// start; a drop onto Ovra itself comes as any drop does.
#[tauri::command]
pub(crate) fn ovra_drag_out(
    webview: tauri::Webview,
    project: ProjectId,
    paths: Vec<String>,
) -> Result<(), String> {
    let files = files_of(&webview, &project, &paths)?;
    #[cfg(target_os = "macos")]
    {
        let app = webview.app_handle().clone();
        let (tx, rx) = std::sync::mpsc::channel();
        app.clone()
            .run_on_main_thread(move || {
                let tell = move |drag: mac::Drag| {
                    let message = match drag {
                        mac::Drag::Started => serde_json::json!({ "dragOutStart": true }),
                        mac::Drag::Ended => serde_json::json!({ "dragOutEnd": true }),
                        mac::Drag::Failed(reason) => serde_json::json!({ "dragOutFailed": reason }),
                    };
                    if let Some(mailboxes) = app.try_state::<crate::mailbox::Mailboxes>() {
                        mailboxes.send("main", message);
                    }
                };
                let _ = tx.send(mac::arm(files, Box::new(tell)));
            })
            .map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = files;
        Err("Dragging files out of Ovra works on macOS only for now.".to_owned())
    }
}

/// Puts the files at `paths` of `project` on the clipboard as files, so
/// Finder pastes copies and a chat attaches them.
#[tauri::command]
pub(crate) fn ovra_copy_files(
    webview: tauri::Webview,
    project: ProjectId,
    paths: Vec<String>,
) -> Result<(), String> {
    let files = files_of(&webview, &project, &paths)?;
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        webview
            .app_handle()
            .run_on_main_thread(move || {
                let _ = tx.send(mac::copy(&files));
            })
            .map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = files;
        Err("Copying files out of Ovra works on macOS only for now.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_armed_drag_starts_once_the_pointer_moves_in_the_same_window() {
        let mut g = Gesture::default();
        // Armed with the button up: nothing.
        assert!(!g.arm());
        g.follow(Mouse::Down, (10.0, 10.0), 1);
        assert!(!g.follow(Mouse::Dragged, (20.0, 10.0), 1), "not armed yet");
        assert!(g.arm());
        assert!(!g.follow(Mouse::Dragged, (12.0, 11.0), 1), "under the slop");
        assert!(!g.follow(Mouse::Dragged, (30.0, 10.0), 2), "another window");
        assert!(g.follow(Mouse::Dragged, (14.0, 10.0), 1));
        assert!(!g.follow(Mouse::Dragged, (40.0, 10.0), 1), "starts once");

        // Button up before a drag disarms it; a new press needs a new arm.
        g.follow(Mouse::Down, (0.0, 0.0), 1);
        g.arm();
        g.follow(Mouse::Up, (0.0, 0.0), 1);
        g.follow(Mouse::Down, (0.0, 0.0), 1);
        assert!(!g.follow(Mouse::Dragged, (50.0, 0.0), 1));
    }

    #[test]
    fn project_files_are_inside_the_project_and_on_disk() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir(dir.path().join("src")).expect("dir");
        std::fs::write(dir.path().join("src/a.txt"), "a").expect("file");
        let root = dir.path();

        let got = project_files(root, &["src/a.txt".into(), "src".into()]).expect("files");
        assert_eq!(got, vec![root.join("src").join("a.txt"), root.join("src")]);

        for bad in ["../outside", "/etc/passwd", "", ".", "missing.txt"] {
            assert!(project_files(root, &[bad.into()]).is_err(), "{bad}");
        }
        assert!(project_files(root, &[]).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_project_are_refused() {
        let outside = tempfile::tempdir().expect("temp dir");
        std::fs::write(outside.path().join("secret"), "s").expect("file");
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        std::fs::write(root.join("a.txt"), "a").expect("file");
        let link =
            |to: &Path, name: &str| std::os::unix::fs::symlink(to, root.join(name)).expect("link");
        link(outside.path(), "out");
        link(&outside.path().join("secret"), "shot.png");
        link(&root.join("missing"), "dangling");
        link(&root.join("a.txt"), "inside");

        for bad in ["out/secret", "shot.png", "dangling"] {
            assert!(project_files(root, &[bad.into()]).is_err(), "{bad}");
        }
        assert_eq!(
            project_files(root, &["inside".into()]).expect("inside"),
            vec![root.join("inside")]
        );
    }
}
