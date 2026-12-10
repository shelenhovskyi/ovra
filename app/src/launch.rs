//! Folders and files the person opens Ovra with from outside its window:
//! `ovra ~/code/app` in a terminal, a second launch while Ovra runs (the
//! single-instance plugin hands over its arguments), and on macOS a folder
//! dropped on the Dock icon or opened with Ovra in the Finder. Each becomes a
//! target the main window opens through `projects.add`, like a typed path
//! (`ui/src/outside/launch.ts`). An `ovra://` link among them goes to the
//! window as a link (`links.rs`). Both wait here until the window listens.

use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde_json::json;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use crate::links::{Link, is_link, link};
use crate::mailbox::Mailboxes;

/// What one path opens: a project folder and, for a file, the file's path
/// in it (with `/`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Target {
    pub(crate) folder: String,
    pub(crate) file: Option<String>,
}

/// What the paths `args` (the program's name left out) open; relative ones
/// are read from `cwd`. Flags and links are not paths; paths that do not
/// exist come back apart, for the person to hear about. A launch with a
/// link opens no paths at all: a link with a raw `"` could hand Windows'
/// `"%1"` more arguments, and those must not open as folders.
pub(crate) fn targets(args: &[String], cwd: &Path) -> (Vec<Target>, Vec<String>) {
    let mut found = Vec::new();
    let mut missing = Vec::new();
    if args.iter().any(|a| is_link(a)) {
        return (found, missing);
    }
    let paths = args
        .iter()
        .filter(|a| !a.is_empty() && !a.starts_with('-') && !is_link(a));
    for arg in paths {
        match target(&normalize(&cwd.join(arg))) {
            Some(target) => found.push(target),
            None => missing.push(arg.clone()),
        }
    }
    (found, missing)
}

/// A folder opens as it is; a file opens its git repository (else its own
/// folder) and then the file. `None` when nothing is at `path`.
pub(crate) fn target(path: &Path) -> Option<Target> {
    let text = |p: &Path| p.to_str().map(str::to_owned);
    if path.is_dir() {
        return Some(Target {
            folder: text(path)?,
            file: None,
        });
    }
    if !path.is_file() {
        return None;
    }
    let parent = path.parent()?;
    let root = parent
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(parent);
    let inside = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = inside.iter().map(|part| part.to_str()).collect();
    Some(Target {
        folder: text(root)?,
        file: Some(parts?.join("/")),
    })
}

/// `path` without `.` and `..` parts, read without the disk: a link stays
/// as the person named it.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The links among `args`: Windows and Linux hand a clicked link to a new
/// launch as its argument.
pub(crate) fn links(args: &[String]) -> Vec<Link> {
    args.iter()
        .filter(|a| is_link(a))
        .map(|a| link(a))
        .collect()
}

/// What came for the main window before it listened: `{ "open": targets }`
/// and `{ "link": link }` messages, in order.
#[derive(Default)]
pub(crate) struct Waiting(Mutex<Option<Vec<serde_json::Value>>>);

impl Waiting {
    /// The window listens now: what waited goes to it, and from now on
    /// targets go at once.
    pub(crate) fn listening(&self, mailboxes: &Mailboxes) {
        let waited = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .unwrap_or_default();
        for message in waited {
            mailboxes.send("main", message);
        }
    }
}

/// Opens what `args` name, read from `cwd`, in the main window, and brings
/// it up; says which paths were not found. Links come alone.
pub(crate) fn open_args<R: tauri::Runtime>(app: &tauri::AppHandle<R>, args: &[String], cwd: &Path) {
    for link in links(args) {
        open_link(app, link);
    }
    let (found, missing) = targets(args, cwd);
    if !missing.is_empty() {
        app.dialog()
            .message(format!("Ovra could not find {}.", missing.join(", ")))
            .title("Not found")
            .kind(tauri_plugin_dialog::MessageDialogKind::Warning)
            .show(|_| {});
    }
    open(app, found);
}

/// Hands `found` to the main window, or keeps it until the window listens.
pub(crate) fn open<R: tauri::Runtime>(app: &tauri::AppHandle<R>, found: Vec<Target>) {
    if !found.is_empty() {
        deliver(app, json!({ "open": found }));
    }
}

/// Hands `link` to the main window, or keeps it until the window listens;
/// says when it is not a link Ovra opens.
pub(crate) fn open_link<R: tauri::Runtime>(app: &tauri::AppHandle<R>, link: Link) {
    if link == Link::Unknown {
        app.dialog()
            .message("Ovra cannot open this link.")
            .title("Unknown link")
            .kind(tauri_plugin_dialog::MessageDialogKind::Warning)
            .show(|_| {});
        return;
    }
    deliver(app, json!({ "link": link }));
}

/// Brings the main window up and hands it `message`, or keeps it until the
/// window listens. Only the main window: never another machine's.
fn deliver<R: tauri::Runtime>(app: &tauri::AppHandle<R>, message: serde_json::Value) {
    crate::outside::bring_up(app);
    let Some(waiting) = app.try_state::<Waiting>() else {
        return;
    };
    let mailboxes = app.try_state::<Mailboxes>();
    let listening = mailboxes.as_deref().filter(|m| m.has("main"));
    let mut held = waiting.0.lock().unwrap_or_else(PoisonError::into_inner);
    match (held.as_mut(), listening) {
        (Some(list), _) => list.push(message),
        (None, Some(mailboxes)) => mailboxes.send("main", message),
        (None, None) => *held = Some(vec![message]),
    }
}

/// Folders opened with Ovra from the Finder or the Dock, and `ovra://`
/// links clicked anywhere (`RunEvent::Opened`).
#[cfg(target_os = "macos")]
pub(crate) fn opened<R: tauri::Runtime>(app: &tauri::AppHandle<R>, urls: &[tauri::Url]) {
    for url in urls.iter().filter(|url| url.scheme() == "ovra") {
        open_link(app, link(url.as_str()));
    }
    let found = urls
        .iter()
        .filter_map(|url| url.to_file_path().ok())
        .filter_map(|path| target(&path))
        .collect();
    open(app, found);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| (*a).to_owned()).collect()
    }

    fn text(path: &Path) -> String {
        path.to_str().unwrap_or_default().to_owned()
    }

    #[test]
    fn a_folder_opens_as_it_is_and_relative_paths_read_from_cwd() {
        let home = tempfile::tempdir().expect("temp dir");
        let app = home.path().join("app");
        std::fs::create_dir_all(app.join("src")).expect("folders");
        let (found, missing) = targets(&args(&["app/src/..", "-psn_0_1"]), home.path());
        assert_eq!(
            found,
            vec![Target {
                folder: text(&app),
                file: None
            }]
        );
        assert!(missing.is_empty());
    }

    #[test]
    fn a_file_opens_its_repository_and_then_the_file() {
        let home = tempfile::tempdir().expect("temp dir");
        let repo = home.path().join("repo");
        std::fs::create_dir_all(repo.join(".git")).expect("git");
        std::fs::create_dir_all(repo.join("src/ui")).expect("folders");
        let file = repo.join("src/ui/main.ts");
        std::fs::write(&file, "").expect("file");
        let (found, _) = targets(&args(&[&text(&file)]), Path::new("/elsewhere"));
        assert_eq!(
            found,
            vec![Target {
                folder: text(&repo),
                file: Some("src/ui/main.ts".to_owned())
            }]
        );
    }

    #[test]
    fn a_file_outside_git_opens_its_folder() {
        let home = tempfile::tempdir().expect("temp dir");
        let notes = home.path().join("notes");
        std::fs::create_dir_all(&notes).expect("folder");
        std::fs::write(notes.join("todo.md"), "").expect("file");
        let (found, _) = targets(&args(&["notes/todo.md"]), home.path());
        assert_eq!(
            found,
            vec![Target {
                folder: text(&notes),
                file: Some("todo.md".to_owned())
            }]
        );
    }

    #[test]
    fn links_are_not_paths() {
        let home = tempfile::tempdir().expect("temp dir");
        let given = args(&["ovra://task/s4", "ovra://nope"]);
        let (found, missing) = targets(&given, home.path());
        assert!(found.is_empty() && missing.is_empty());
        assert_eq!(
            links(&given),
            vec![
                Link::Task {
                    id: "s4".to_owned()
                },
                Link::Unknown
            ]
        );
    }

    #[test]
    fn links_come_alone() {
        let home = tempfile::tempdir().expect("temp dir");
        let dir = text(home.path());
        let given = args(&["ovra://task/s1\"", &dir, "gone"]);
        let (found, missing) = targets(&given, home.path());
        assert!(found.is_empty() && missing.is_empty());
        assert_eq!(links(&given), vec![Link::Unknown]);
    }

    #[test]
    fn a_path_that_is_not_there_comes_back_apart() {
        let home = tempfile::tempdir().expect("temp dir");
        let (found, missing) = targets(&args(&["gone"]), home.path());
        assert!(found.is_empty());
        assert_eq!(missing, args(&["gone"]));
    }
}
