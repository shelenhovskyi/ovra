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
use ovra_core::services::ProjectStore;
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
    let importer = webview
        .try_state::<crate::Importer>()
        .ok_or("Ovra is still starting.")?;
    let root = importer.projects.get(project).map_err(|e| e.message)?.root;
    project_files(Path::new(&root), paths)
}

/// Starts dragging the files at `paths` of `project` from where the
/// pointer is, as files other apps take. When the drag is over the window
/// hears `dragOutEnd`; a drop onto Ovra itself comes as any drop does.
#[tauri::command]
pub(crate) fn ovra_drag_out(
    webview: tauri::Webview,
    project: ProjectId,
    paths: Vec<String>,
) -> Result<(), String> {
    let files = files_of(&webview, &project, &paths)?;
    #[cfg(target_os = "macos")]
    {
        let window = webview.window();
        let view = window.ns_view().map_err(|e| e.to_string())? as usize;
        let app = webview.app_handle().clone();
        let (tx, rx) = std::sync::mpsc::channel();
        app.clone()
            .run_on_main_thread(move || {
                let ended = Box::new(move || {
                    if let Some(mailboxes) = app.try_state::<crate::mailbox::Mailboxes>() {
                        mailboxes.send("main", serde_json::json!({ "dragOutEnd": true }));
                    }
                });
                let _ = tx.send(mac::start_drag(
                    view as *mut std::ffi::c_void,
                    &files,
                    ended,
                ));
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
