//! Opens files in other applications: the user's external editor from
//! `$VISUAL` or `$EDITOR`, else the platform's default handler (`open` on
//! macOS, `explorer` on Windows, `xdg-open` elsewhere). Web pages go to the
//! default handler, which is the system browser. A file the default handler
//! would run (see [`launcher`]) is only ever given to an editor. Files and
//! folders can also be shown in the system file manager ([`reveal`]).
//! Contract: `ovra_services::Opener`.

mod editor;
mod launcher;
mod reveal;

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ovra_services::path::RelPath;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{Opener, Result};

use editor::{Invocation, Platform, candidates, editor_name, system_handler};

/// The real opener.
#[derive(Debug, Default)]
pub struct SystemOpener {}

impl SystemOpener {
    pub fn new() -> Self {
        Self {}
    }
}

impl Opener for SystemOpener {
    fn open_in_editor(&self, root: &Path, path: &RelPath, line: Option<u32>) -> Result<()> {
        let file = inside(root, path)?;
        let plan = candidates(
            |var| std::env::var_os(var),
            Platform::current(),
            &file,
            line,
        );
        launch_first(&safe(plan, &file, path)?, spawn_detached)
    }

    fn open_url(&self, url: &str) -> Result<()> {
        let handler = system_handler(Platform::current(), url.as_ref());
        launch_first(&[handler], spawn_detached)
    }

    fn reveal(&self, root: &Path, path: &RelPath) -> Result<()> {
        let (shown, real) = resolved(root, path)?;
        let kind = if path.is_root() {
            reveal::Kind::Root
        } else if real.is_dir() {
            reveal::Kind::Folder
        } else {
            reveal::Kind::File
        };
        let plan = reveal::plan(Platform::current(), &shown, kind)?;
        reveal::run_in_order(plan, reveal::start)
    }

    fn open_default(&self, root: &Path, path: &RelPath) -> Result<()> {
        let file = handed_over(root, path)?;
        let handler = system_handler(Platform::current(), file.as_os_str());
        launch_first(&[handler], spawn_detached)
    }

    fn open_with(&self, root: &Path, path: &RelPath, app: &Path) -> Result<()> {
        let file = handed_over(root, path)?;
        // The picked app may be one that runs what it opens (Terminal, Script
        // Editor): a file with an exec bit is a program there, whatever its type.
        if launcher::is_executable(&file) {
            return Err(runs(path));
        }
        let plan = with_app(Platform::current(), app, &file, root, &app_folders())?;
        launch_first(&[plan], spawn_detached)
    }
}

/// The regular file `path` under `root`, as [`inside`] gives it, refused
/// when an app could run it as a program: only an editor gets those.
fn handed_over(root: &Path, path: &RelPath) -> Result<PathBuf> {
    let file = inside(root, path)?;
    if could_run(&file) {
        return Err(runs(path));
    }
    Ok(file)
}

/// Whether the default handler might run `file`, judged by its own name and
/// by the name of the file its links lead to: `README.md` linked to
/// `install.command` is a program to `open`.
fn could_run(file: &Path) -> bool {
    launcher::may_run(file)
        || std::fs::canonicalize(file).is_ok_and(|real| launcher::may_run(&real))
}

/// The folders whose apps Open with… may start: the system's and the
/// person's Applications folders, never a project or a task copy, so a page
/// cannot start an app bundle an agent wrote.
fn app_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = [
        "/Applications",
        "/System/Applications",
        "/System/Library/CoreServices/Applications",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    if let Some(home) = std::env::var_os("HOME") {
        folders.push(Path::new(&home).join("Applications"));
    }
    folders
}

fn runs(path: &RelPath) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Forbidden,
        format!(
            "{path} could run as a program, so Ovra shows it here and does not hand it to another app"
        ),
    )
}

/// Apps that run the files they open as programs or scripts, whatever their
/// type or exec bit. Open with… never hands a file to them.
const RUNNERS: &[&str] = &[
    "Python Launcher.app",
    "Terminal.app",
    "iTerm.app",
    "Script Editor.app",
    "Automator.app",
    "Automator Application Stub.app",
    "Installer.app",
    "Ghostty.app",
    "Warp.app",
    "Alacritty.app",
    "kitty.app",
    "WezTerm.app",
];

/// `open -a <app> <file>` on macOS, for an app bundle (`*.app` folder) the
/// person picked. The bundle, with links resolved, must lie in one of
/// `folders` and not in the project `root`; other platforms cannot name an
/// app this way.
fn with_app(
    platform: Platform,
    app: &Path,
    file: &Path,
    root: &Path,
    folders: &[PathBuf],
) -> Result<Invocation> {
    if platform != Platform::Macos {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "choosing an app is supported on macOS only",
        ));
    }
    let not_an_app = || {
        ProtocolError::new(
            ErrorCode::BadRequest,
            format!("{} is not an app", app.display()),
        )
    };
    let bundle = app
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"));
    if !app.is_absolute() || !bundle {
        return Err(not_an_app());
    }
    let real = std::fs::canonicalize(app).map_err(|_| not_an_app())?;
    let real_bundle = real
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"));
    if !real.is_dir() || !real_bundle {
        return Err(not_an_app());
    }
    let in_project = std::fs::canonicalize(root).is_ok_and(|r| real.starts_with(r));
    let installed = folders
        .iter()
        .filter_map(|f| std::fs::canonicalize(f).ok())
        .any(|f| real.starts_with(f));
    let runner = real.file_name().is_some_and(|n| {
        RUNNERS
            .iter()
            .any(|r| n.to_string_lossy().eq_ignore_ascii_case(r))
    });
    if runner {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!(
                "{} runs what it opens, so Ovra does not hand files to it",
                app.display()
            ),
        ));
    }
    if in_project || !installed {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!(
                "{} is not in an Applications folder, so Ovra does not start it",
                app.display()
            ),
        ));
    }
    Ok(Invocation {
        program: "open".into(),
        args: vec!["-a".into(), real.into(), file.into()],
    })
}

/// The regular file `path` under `root` with symlinks resolved, refused when
/// it resolves outside `root`. Checked at the time of the call: hard links,
/// and a file or folder swapped for a link between this check and the
/// handler opening it, are not detected.
fn inside(root: &Path, path: &RelPath) -> Result<PathBuf> {
    let (shown, real) = resolved(root, path)?;
    if !real.is_file() {
        return Err(not_found(path));
    }
    Ok(shown)
}

fn not_found(path: &RelPath) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("no such file: {path}"))
}

/// `path` under `root` with symlinks resolved, refused when it resolves
/// outside `root`: the path to show and the resolved one. The path to show
/// is under `root` as given, so on Windows a program gets `C:\p\a.rs`, not
/// the verbatim `\\?\C:\p\a.rs` that `canonicalize` returns; a relative
/// `root` gives the resolved path, so no argument starts with `-`.
fn resolved(root: &Path, path: &RelPath) -> Result<(PathBuf, PathBuf)> {
    let real_root = std::fs::canonicalize(root).map_err(|_| not_found(path))?;
    let real = std::fs::canonicalize(path.under(root)).map_err(|_| not_found(path))?;
    let Ok(rest) = real.strip_prefix(&real_root) else {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{path} points outside the project"),
        ));
    };
    let shown = if !root.is_absolute() {
        real.clone()
    } else if rest.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(rest)
    };
    Ok((shown, real))
}

/// Programs that hand a file to its default handler, wherever they come
/// from (`EDITOR=xdg-open` too). `EDITOR="open -a TextEdit"` is dropped with
/// them for launchers: telling it apart is not worth the risk.
const HANDLERS: &[&str] = &[
    "open",
    "xdg-open",
    "gio",
    "gvfs-open",
    "kde-open",
    "kde-open5",
    "gnome-open",
    "exo-open",
    "mimeopen",
    "handlr",
    "wslview",
    "wsl-open",
    "explorer",
    "start",
    "cmd",
    "rundll32",
    "powershell",
    "pwsh",
];

/// `plan` without the default handler when that would run `file` as a
/// program; refused when no editor is left to open it.
fn safe(mut plan: Vec<Invocation>, file: &Path, path: &RelPath) -> Result<Vec<Invocation>> {
    if could_run(file) {
        plan.retain(|i| !HANDLERS.contains(&editor_name(&i.program).as_str()));
        if plan.is_empty() {
            return Err(runs(path));
        }
    }
    Ok(plan)
}

/// Starts the first invocation that spawns. A missing or broken editor in
/// `$VISUAL` falls through to the next candidate.
fn launch_first(
    plan: &[Invocation],
    mut spawn: impl FnMut(&Invocation) -> io::Result<()>,
) -> Result<()> {
    let mut failures = Vec::new();
    for invocation in plan {
        match spawn(invocation) {
            Ok(()) => return Ok(()),
            Err(e) => failures.push(format!("{}: {e}", invocation.program.to_string_lossy())),
        }
    }
    Err(ProtocolError::new(
        ErrorCode::Unavailable,
        format!(
            "could not start a program to open it ({}); set $VISUAL to a graphical editor",
            failures.join("; ")
        ),
    ))
}

/// Starts the program without waiting for it; a background thread reaps it.
fn spawn_detached(invocation: &Invocation) -> io::Result<()> {
    let mut command = Command::new(&invocation.program);
    if let Some(path) = ovra_services::child_path::login() {
        command.env("PATH", path);
    }
    let mut child = command
        .args(&invocation.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inv(program: &str) -> Invocation {
        Invocation {
            program: program.into(),
            args: vec!["/f".into()],
        }
    }

    fn rel(raw: &str) -> RelPath {
        RelPath::parse(raw).unwrap_or_else(|e| panic!("{e}"))
    }

    fn code(r: Result<PathBuf>) -> Option<ErrorCode> {
        r.err().map(|e| e.code)
    }

    #[test]
    fn missing_file_is_not_found() {
        let r = SystemOpener::new().open_in_editor(Path::new("/no/such"), &rel("ovra-file"), None);
        assert_eq!(r.err().map(|e| e.code), Some(ErrorCode::NotFound));
    }

    #[test]
    fn opens_only_regular_files_that_resolve_inside_the_root() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (root, outside) = (tmp.path().join("p"), tmp.path().join("secret.txt"));
        let write = |p: &Path| std::fs::write(p, "x").unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(root.join("src")).unwrap_or_else(|e| panic!("{e}"));
        write(&root.join("src/a.rs"));
        write(&outside);

        let given = Some(root.join("src").join("a.rs"));
        assert_eq!(inside(&root, &rel("src/a.rs")).ok(), given);
        assert_eq!(code(inside(&root, &rel("src"))), Some(ErrorCode::NotFound));
        assert_eq!(
            code(inside(&root, &rel("src/b.rs"))),
            Some(ErrorCode::NotFound)
        );

        #[cfg(unix)]
        {
            let link = |to: &Path, at: &str| {
                std::os::unix::fs::symlink(to, root.join(at)).unwrap_or_else(|e| panic!("{e}"))
            };
            link(&outside, "src/leak.txt");
            link(tmp.path(), "up");
            link(&root.join("src/a.rs"), "src/alias.rs");
            assert_eq!(
                code(inside(&root, &rel("src/leak.txt"))),
                Some(ErrorCode::Forbidden)
            );
            assert_eq!(
                code(inside(&root, &rel("up/secret.txt"))),
                Some(ErrorCode::Forbidden)
            );
            assert_eq!(inside(&root, &rel("src/alias.rs")).ok(), given);
            // A link to a launcher is judged by the launcher's name.
            write(&root.join("src/setup.exe"));
            link(&root.join("src/setup.exe"), "src/notes.md");
            let resolved = inside(&root, &rel("src/notes.md")).unwrap_or_else(|e| panic!("{e}"));
            assert!(launcher::may_run(&resolved));
            // A root that is itself a link: both sides are resolved.
            link(&root, "../alias-root");
            let alias = tmp.path().join("alias-root");
            let shown = Some(alias.join("src").join("a.rs"));
            assert_eq!(inside(&alias, &rel("src/a.rs")).ok(), shown);
        }
    }

    #[test]
    fn reveals_files_folders_and_the_root_inside_it_only() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = tmp.path().join("p");
        std::fs::create_dir_all(root.join("src")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join("src/a.rs"), "x").unwrap_or_else(|e| panic!("{e}"));
        let shown = |raw: &str| resolved(&root, &rel(raw)).map(|(shown, _)| shown);

        assert_eq!(shown("").ok(), Some(root.clone()));
        assert_eq!(shown("src").ok(), Some(root.join("src")));
        assert_eq!(shown("src/a.rs").ok(), Some(root.join("src").join("a.rs")));
        assert_eq!(code(shown("src/b.rs")), Some(ErrorCode::NotFound));
        let missing = SystemOpener::new().reveal(&root, &rel("nope"));
        assert_eq!(missing.err().map(|e| e.code), Some(ErrorCode::NotFound));

        #[cfg(unix)]
        {
            let outside = tmp.path().join("out");
            std::fs::create_dir(&outside).unwrap_or_else(|e| panic!("{e}"));
            std::os::unix::fs::symlink(&outside, root.join("out"))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(code(shown("out")), Some(ErrorCode::Forbidden));
            let refused = SystemOpener::new().reveal(&root, &rel("out"));
            assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
        }
    }

    #[test]
    fn a_launcher_goes_only_to_an_editor() {
        let path = rel("tools/setup.exe");
        let file = Path::new("/p/tools/setup.exe");
        let handler = system_handler(Platform::current(), file.as_os_str());
        let editor = inv("code");
        let plan = safe(vec![editor.clone(), handler.clone()], file, &path);
        assert_eq!(plan.ok(), Some(vec![editor]));
        let refused = safe(vec![handler.clone()], file, &path);
        assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
        let text = Path::new("/p/notes.md");
        let handler = system_handler(Platform::current(), text.as_os_str());
        let kept = safe(vec![handler.clone()], text, &rel("notes.md"));
        assert_eq!(kept.ok(), Some(vec![handler]));
        // `EDITOR=xdg-open` is a handler too.
        let disguised = safe(vec![inv("/usr/bin/xdg-open"), inv("gio")], file, &path);
        assert_eq!(disguised.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    }

    #[test]
    fn hands_over_documents_only() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = tmp.path();
        for name in ["notes.md", "setup.sh"] {
            std::fs::write(root.join(name), "x").unwrap_or_else(|e| panic!("{e}"));
        }
        assert_eq!(
            handed_over(root, &rel("notes.md")).ok(),
            Some(root.join("notes.md"))
        );
        assert_eq!(
            code(handed_over(root, &rel("setup.sh"))),
            Some(ErrorCode::Forbidden)
        );
        assert_eq!(
            code(handed_over(root, &rel("gone.md"))),
            Some(ErrorCode::NotFound)
        );
        let refused = SystemOpener::new().open_default(root, &rel("setup.sh"));
        assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
        let refused = SystemOpener::new().open_with(root, &rel("setup.sh"), Path::new("/A.app"));
        assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    }

    #[test]
    fn opens_with_an_installed_app_bundle_on_macos_only() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = |p: &Path| std::fs::create_dir_all(p).unwrap_or_else(|e| panic!("{e}"));
        let (apps, project) = (tmp.path().join("Applications"), tmp.path().join("p"));
        let app = apps.join("Preview.app");
        dir(&app);
        dir(&project.join("build/Evil.app"));
        let real_apps = std::fs::canonicalize(&apps).unwrap_or_else(|e| panic!("{e}"));
        let folders = [apps.clone()];
        let file = Path::new("/p/a.html");
        let with = |app: &Path| with_app(Platform::Macos, app, file, &project, &folders);
        let plan = with(&app).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(plan.program, "open");
        let given = real_apps.join("Preview.app").into_os_string();
        assert_eq!(plan.args, ["-a".into(), given, file.as_os_str().to_owned()]);
        let refused = |app: &Path| with(app).err().map(|e| e.code);
        assert_eq!(refused(&apps.join("Gone.app")), Some(ErrorCode::BadRequest));
        assert_eq!(refused(&apps), Some(ErrorCode::BadRequest));
        assert_eq!(
            refused(Path::new("Preview.app")),
            Some(ErrorCode::BadRequest)
        );
        // An app an agent built in the project, or anywhere outside the Applications folders.
        let built = project.join("build/Evil.app");
        assert_eq!(refused(&built), Some(ErrorCode::Forbidden));
        dir(&tmp.path().join("Downloads/Other.app"));
        let downloaded = tmp.path().join("Downloads/Other.app");
        assert_eq!(refused(&downloaded), Some(ErrorCode::Forbidden));
        #[cfg(unix)]
        {
            // A link in Applications to the project's app is judged where it leads.
            std::os::unix::fs::symlink(&built, apps.join("Linked.app"))
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                refused(&apps.join("Linked.app")),
                Some(ErrorCode::Forbidden)
            );
        }
        // Apps that run what they open.
        dir(&apps.join("Python 3.13/Python Launcher.app"));
        let launcher = apps.join("Python 3.13/Python Launcher.app");
        assert_eq!(refused(&launcher), Some(ErrorCode::Forbidden));
        dir(&apps.join("Utilities/Terminal.app"));
        assert_eq!(
            refused(&apps.join("Utilities/Terminal.app")),
            Some(ErrorCode::Forbidden)
        );
        let elsewhere = with_app(Platform::Unix, &app, file, &project, &folders);
        assert_eq!(
            elsewhere.err().map(|e| e.code),
            Some(ErrorCode::Unavailable)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_disguised_as_a_document_is_judged_by_its_target() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = tmp.path();
        std::fs::write(root.join("install.command"), "x").unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(root.join("install.command"), root.join("README.md"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            code(handed_over(root, &rel("README.md"))),
            Some(ErrorCode::Forbidden)
        );
        // An exec bit makes a document a program to an app that runs what it opens.
        let notes = root.join("notes.md");
        std::fs::write(&notes, "x").unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(&notes, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(handed_over(root, &rel("notes.md")).is_ok());
        let refused = SystemOpener::new().open_with(root, &rel("notes.md"), Path::new("/A.app"));
        assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    }

    #[test]
    fn falls_through_to_the_next_candidate() {
        let mut tried = Vec::new();
        let r = launch_first(&[inv("broken"), inv("works"), inv("unused")], |i| {
            tried.push(i.program.clone());
            if i.program == "broken" {
                Err(io::ErrorKind::NotFound.into())
            } else {
                Ok(())
            }
        });
        assert!(r.is_ok());
        assert_eq!(tried, ["broken", "works"]);
    }

    #[test]
    fn reports_every_failure_when_nothing_starts() {
        let r = launch_first(&[inv("a"), inv("b")], |_| {
            Err(io::ErrorKind::NotFound.into())
        });
        let err = r.expect_err("no candidate started");
        assert_eq!(err.code, ErrorCode::Unavailable);
        assert!(
            err.message.contains("a: ") && err.message.contains("b: "),
            "{}",
            err.message
        );
    }

    #[test]
    fn a_missing_program_fails_to_spawn() {
        let missing = spawn_detached(&inv("ovra-definitely-missing-editor"));
        assert_eq!(
            missing.err().map(|e| e.kind()),
            Some(io::ErrorKind::NotFound)
        );
    }
}
